// SPDX-License-Identifier: GPL-2.0-only

use std::fs::{self, File};
use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::cli::RunArgs;
use crate::image::ensure_esp_for_run;
use crate::ovmf::{prepare_writable_vars, resolve_ovmf};

pub const DEFAULT_QEMU_BIN: &str = "qemu-system-x86_64";
pub const DEFAULT_HEADLESS_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QemuInvocation {
    pub program: String,
    pub args: Vec<String>,
    pub timeout: Option<Duration>,
    pub allow_timeout: bool,
    pub log_path: Option<PathBuf>,
    pub headless: bool,
}

pub fn default_serial_log_path(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join("target")
        .join("evoflix")
        .join("serial.log")
}

pub fn build_qemu_invocation(
    workspace_root: &Path,
    args: &RunArgs,
) -> Result<QemuInvocation, String> {
    let prepared = ensure_esp_for_run(workspace_root, &args.image)?;
    let firmware = resolve_ovmf(
        args.ovmf_code.as_deref(),
        args.ovmf_vars.as_deref(),
        args.dry_run,
    )?;
    let vars_copy =
        prepare_writable_vars(&firmware, workspace_root, args.reset_nvram, args.dry_run)?;

    let program = args
        .qemu_bin
        .clone()
        .or_else(|| std::env::var("EVOFLIX_QEMU").ok())
        .unwrap_or_else(|| String::from(DEFAULT_QEMU_BIN));

    let mut qemu_args = vec![String::from("-machine"), String::from("q35")];
    if args.kvm {
        qemu_args.push(String::from("-enable-kvm"));
        qemu_args.push(String::from("-cpu"));
        qemu_args.push(String::from("host"));
    }
    qemu_args.push(String::from("-m"));
    qemu_args.push(args.memory.clone());

    qemu_args.push(String::from("-drive"));
    qemu_args.push(format!(
        "if=pflash,format=raw,readonly=on,file={}",
        normalize_qemu_path(workspace_root, &firmware.code)
    ));
    if let Some(vars_path) = &vars_copy {
        qemu_args.push(String::from("-drive"));
        qemu_args.push(format!(
            "if=pflash,format=raw,file={}",
            normalize_qemu_path(workspace_root, vars_path)
        ));
    }

    qemu_args.push(String::from("-drive"));
    qemu_args.push(format!(
        "format=raw,file=fat:rw:{}",
        normalize_qemu_path(workspace_root, &prepared.esp_dir)
    ));

    if args.headless {
        qemu_args.extend([
            String::from("-display"),
            String::from("none"),
            String::from("-serial"),
            String::from("stdio"),
            String::from("-monitor"),
            String::from("none"),
            String::from("-no-reboot"),
        ]);
    } else if args.no_display {
        qemu_args.extend([
            String::from("-display"),
            String::from("none"),
            String::from("-serial"),
            String::from("mon:stdio"),
        ]);
    } else {
        qemu_args.extend([String::from("-serial"), String::from("mon:stdio")]);
    }

    qemu_args.extend(args.extra_qemu_args.iter().cloned());

    let timeout = match args.timeout_secs {
        Some(secs) => Some(Duration::from_secs(secs)),
        None if args.headless => Some(Duration::from_secs(DEFAULT_HEADLESS_TIMEOUT_SECS)),
        None => None,
    };

    let log_path = match &args.log_path {
        Some(path) => Some(path.clone()),
        None if args.headless => Some(default_serial_log_path(workspace_root)),
        None => None,
    };

    Ok(QemuInvocation {
        program,
        args: qemu_args,
        timeout,
        allow_timeout: args.allow_timeout,
        log_path,
        headless: args.headless,
    })
}

pub fn execute_run(workspace_root: &Path, args: &RunArgs) -> Result<(), String> {
    let invocation = build_qemu_invocation(workspace_root, args)?;
    let rendered = format_command_line(&invocation.program, &invocation.args);

    if args.dry_run {
        println!("{rendered}");
        return Ok(());
    }

    eprintln!("[xtask] executing: {rendered}");
    execute_command(&invocation)
}

pub fn execute_command(invocation: &QemuInvocation) -> Result<(), String> {
    let capture_mode = invocation.timeout.is_some() || invocation.log_path.is_some();

    let mut cmd = Command::new(&invocation.program);
    cmd.args(&invocation.args);

    if !capture_mode {
        let status = cmd
            .stdin(if invocation.headless {
                Stdio::null()
            } else {
                Stdio::inherit()
            })
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .map_err(|err| spawn_error(&invocation.program, err))?;
        return check_exit_status(status.code(), &invocation.program);
    }

    let log_writer = open_log_writer(invocation.log_path.as_deref())?;
    let mut child = match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            drop(log_writer);
            if let Some(path) = &invocation.log_path {
                let _ = fs::remove_file(path);
            }
            return Err(spawn_error(&invocation.program, err));
        }
    };

    let stdout_thread = child
        .stdout
        .take()
        .map(|pipe| spawn_tee_thread(pipe, Arc::clone(&log_writer), false));
    let stderr_thread = child
        .stderr
        .take()
        .map(|pipe| spawn_tee_thread(pipe, Arc::clone(&log_writer), true));

    let started = Instant::now();
    let mut timed_out = false;
    let mut exit_status = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_status = Some(status);
                break;
            }
            Ok(None) => {
                if let Some(limit) = invocation.timeout
                    && started.elapsed() >= limit
                {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                let _ = child.kill();
                return Err(format!(
                    "failed while waiting for '{}': {err}",
                    invocation.program
                ));
            }
        }
    }

    if let Some(handle) = stdout_thread {
        let _ = handle.join();
    }
    if let Some(handle) = stderr_thread {
        let _ = handle.join();
    }
    if let Ok(mut guard) = log_writer.lock()
        && let Some(writer) = guard.as_mut()
    {
        let _ = writer.flush();
    }

    if timed_out {
        let secs = invocation.timeout.map_or(0, |d| d.as_secs());
        let log_note = invocation
            .log_path
            .as_ref()
            .map(|p| format!("; serial log captured at '{}'", p.display()))
            .unwrap_or_default();
        if invocation.allow_timeout {
            eprintln!("[xtask] process stopped after {secs}s timeout (--allow-timeout){log_note}");
            return Ok(());
        }
        return Err(format!(
            "'{}' timed out after {secs}s{log_note}",
            invocation.program
        ));
    }

    let code = exit_status.and_then(|s| s.code());
    check_exit_status(code, &invocation.program)
}

fn open_log_writer(path: Option<&Path>) -> Result<Arc<Mutex<Option<BufWriter<File>>>>, String> {
    let Some(path) = path else {
        return Ok(Arc::new(Mutex::new(None)));
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create log directory '{}': {err}",
                parent.display()
            )
        })?;
    }
    let file = File::create(path)
        .map_err(|err| format!("failed to create log file '{}': {err}", path.display()))?;
    Ok(Arc::new(Mutex::new(Some(BufWriter::new(file)))))
}

fn spawn_tee_thread<R: Read + Send + 'static>(
    mut reader: R,
    log_writer: Arc<Mutex<Option<BufWriter<File>>>>,
    to_stderr: bool,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = &buf[..n];
                    if to_stderr {
                        let mut err = io::stderr().lock();
                        let _ = err.write_all(chunk);
                        let _ = err.flush();
                    } else {
                        let mut out = io::stdout().lock();
                        let _ = out.write_all(chunk);
                        let _ = out.flush();
                    }
                    if let Ok(mut guard) = log_writer.lock()
                        && let Some(writer) = guard.as_mut()
                    {
                        let _ = writer.write_all(chunk);
                    }
                }
            }
        }
    })
}

fn check_exit_status(code: Option<i32>, program: &str) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(other) => Err(format!("'{program}' exited with status code {other}")),
        None => Err(format!("'{program}' terminated by signal")),
    }
}

fn spawn_error(program: &str, err: io::Error) -> String {
    if err.kind() == ErrorKind::NotFound {
        format!(
            "QEMU binary '{program}' was not found on PATH.\n\
             Install it in WSL2/Ubuntu with: sudo apt-get install -y qemu-system-x86\n\
             Or pass --qemu <PATH> / EVOFLIX_QEMU (see docs/development.md)."
        )
    } else {
        format!("failed to start '{program}': {err}")
    }
}

pub fn normalize_qemu_path(workspace_root: &Path, path: &Path) -> String {
    let display = match path.strip_prefix(workspace_root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().into_owned(),
        Ok(_) => String::from("."),
        Err(_) => path.to_string_lossy().into_owned(),
    };
    let stripped = display.strip_prefix(r"\\?\").unwrap_or(&display);
    stripped.replace('\\', "/")
}

pub fn format_command_line(program: &str, args: &[String]) -> String {
    std::iter::once(shell_quote(program))
        .chain(args.iter().map(|arg| shell_quote(arg)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=,+@".contains(&b))
    {
        return arg.to_string();
    }
    let escaped = arg.replace('\'', "'\"'\"'");
    format!("'{escaped}'")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::ImageArgs;
    use crate::unique_temp_dir;

    #[test]
    fn builds_headless_uefi_serial_command() {
        let root = unique_temp_dir("headless-cmd");
        let efi = root.join("boot.efi");
        let ovmf_code = root.join("OVMF_CODE.fd");
        let ovmf_vars = root.join("OVMF_VARS.fd");
        fs::write(&efi, b"EFI").expect("write efi");
        fs::write(&ovmf_code, b"CODE").expect("write ovmf code");
        fs::write(&ovmf_vars, b"VARS").expect("write ovmf vars");

        let args = RunArgs {
            image: ImageArgs {
                efi: Some(efi),
                ..ImageArgs::default()
            },
            ovmf_code: Some(ovmf_code),
            ovmf_vars: Some(ovmf_vars),
            headless: true,
            no_display: true,
            dry_run: true,
            ..RunArgs::default()
        };

        let inv = build_qemu_invocation(&root, &args).expect("build invocation");
        let rendered = format_command_line(&inv.program, &inv.args);

        assert!(rendered.starts_with("qemu-system-x86_64 "));
        assert!(rendered.contains("-machine q35"));
        assert!(rendered.contains("if=pflash,format=raw,readonly=on,file=OVMF_CODE.fd"));
        assert!(rendered.contains("if=pflash,format=raw,file=target/evoflix/OVMF_VARS.fd"));
        assert!(rendered.contains("format=raw,file=fat:rw:target/evoflix/esp"));
        assert!(rendered.contains("-display none -serial stdio -monitor none -no-reboot"));
        assert_eq!(inv.timeout, Some(Duration::from_secs(30)));
        assert_eq!(inv.log_path, Some(default_serial_log_path(&root)));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn captures_process_output_to_log_file() {
        let root = unique_temp_dir("capture-log");
        let log_path = root.join("logs").join("rustc.log");
        let inv = QemuInvocation {
            program: String::from("rustc"),
            args: vec![String::from("--version")],
            timeout: Some(Duration::from_secs(10)),
            allow_timeout: false,
            log_path: Some(log_path.clone()),
            headless: true,
        };

        execute_command(&inv).expect("execute rustc --version with log capture");
        let logged = fs::read_to_string(&log_path).expect("read captured log");
        assert!(
            logged.contains("rustc"),
            "unexpected log contents: {logged}"
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn terminates_process_on_timeout() {
        #[cfg(windows)]
        let (program, args) = (
            "ping",
            vec![
                String::from("-n"),
                String::from("6"),
                String::from("127.0.0.1"),
            ],
        );
        #[cfg(not(windows))]
        let (program, args) = ("sleep", vec![String::from("5")]);

        let root = unique_temp_dir("timeout");
        let log_path = root.join("timeout.log");
        let inv = QemuInvocation {
            program: String::from(program),
            args,
            timeout: Some(Duration::from_secs(1)),
            allow_timeout: false,
            log_path: Some(log_path.clone()),
            headless: true,
        };

        let err = execute_command(&inv).unwrap_err();
        assert!(
            err.contains("timed out after 1s"),
            "unexpected error: {err}"
        );
        assert!(log_path.is_file(), "log file should exist after timeout");

        let allow_inv = QemuInvocation {
            allow_timeout: true,
            ..inv
        };
        execute_command(&allow_inv).expect("--allow-timeout should succeed");

        let _ = fs::remove_dir_all(root);
    }
}
