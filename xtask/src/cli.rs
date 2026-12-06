// SPDX-License-Identifier: GPL-2.0-only

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Image(ImageArgs),
    Run(RunArgs),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageArgs {
    pub efi: Option<PathBuf>,
    pub kernel: Option<PathBuf>,
    pub esp_dir: Option<PathBuf>,
    pub release: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunArgs {
    pub image: ImageArgs,
    pub ovmf_code: Option<PathBuf>,
    pub ovmf_vars: Option<PathBuf>,
    pub reset_nvram: bool,
    pub memory: String,
    pub qemu_bin: Option<String>,
    pub kvm: bool,
    pub no_display: bool,
    pub headless: bool,
    pub timeout_secs: Option<u64>,
    pub allow_timeout: bool,
    pub log_path: Option<PathBuf>,
    pub dry_run: bool,
    pub extra_qemu_args: Vec<String>,
}

impl Default for RunArgs {
    fn default() -> Self {
        Self {
            image: ImageArgs::default(),
            ovmf_code: None,
            ovmf_vars: None,
            reset_nvram: false,
            memory: String::from("256M"),
            qemu_bin: None,
            kvm: false,
            no_display: false,
            headless: false,
            timeout_secs: None,
            allow_timeout: false,
            log_path: None,
            dry_run: false,
            extra_qemu_args: Vec::new(),
        }
    }
}

pub fn parse_args<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let Some(subcommand) = iter.next() else {
        return Ok(Command::Help);
    };

    match subcommand.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "image" | "prepare" => parse_image_args(iter).map(Command::Image),
        "run" | "qemu" => parse_run_args(iter).map(Command::Run),
        other => Err(format!(
            "unknown xtask subcommand '{other}'. Run 'cargo xtask --help' for usage."
        )),
    }
}

fn parse_image_args<I>(mut iter: I) -> Result<ImageArgs, String>
where
    I: Iterator<Item = String>,
{
    let mut opts = ImageArgs::default();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(String::from(HELP_FLAG_SENTINEL)),
            "--efi" => opts.efi = Some(PathBuf::from(next_value(&mut iter, "--efi")?)),
            "--kernel" => opts.kernel = Some(PathBuf::from(next_value(&mut iter, "--kernel")?)),
            "--esp-dir" => opts.esp_dir = Some(PathBuf::from(next_value(&mut iter, "--esp-dir")?)),
            "--release" => opts.release = true,
            other => return Err(format!("unknown option '{other}' for 'image'")),
        }
    }
    Ok(opts)
}

fn parse_run_args<I>(mut iter: I) -> Result<RunArgs, String>
where
    I: Iterator<Item = String>,
{
    let mut opts = RunArgs::default();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(String::from(HELP_FLAG_SENTINEL)),
            "--" => {
                opts.extra_qemu_args.extend(iter);
                break;
            }
            "--efi" => opts.image.efi = Some(PathBuf::from(next_value(&mut iter, "--efi")?)),
            "--kernel" => {
                opts.image.kernel = Some(PathBuf::from(next_value(&mut iter, "--kernel")?))
            }
            "--esp-dir" => {
                opts.image.esp_dir = Some(PathBuf::from(next_value(&mut iter, "--esp-dir")?))
            }
            "--release" => opts.image.release = true,
            "--ovmf-code" => {
                opts.ovmf_code = Some(PathBuf::from(next_value(&mut iter, "--ovmf-code")?))
            }
            "--ovmf-vars" => {
                opts.ovmf_vars = Some(PathBuf::from(next_value(&mut iter, "--ovmf-vars")?))
            }
            "--reset-nvram" => opts.reset_nvram = true,
            "--memory" => opts.memory = next_value(&mut iter, "--memory")?,
            "--qemu" => opts.qemu_bin = Some(next_value(&mut iter, "--qemu")?),
            "--kvm" => opts.kvm = true,
            "--no-display" => opts.no_display = true,
            "--headless" => {
                opts.headless = true;
                opts.no_display = true;
            }
            "--timeout" => {
                let raw = next_value(&mut iter, "--timeout")?;
                let secs = raw.parse::<u64>().map_err(|_| {
                    format!("invalid --timeout value '{raw}': expected positive integer seconds")
                })?;
                if secs == 0 {
                    return Err(String::from(
                        "invalid --timeout value '0': expected positive integer seconds",
                    ));
                }
                opts.timeout_secs = Some(secs);
            }
            "--allow-timeout" => opts.allow_timeout = true,
            "--log" => opts.log_path = Some(PathBuf::from(next_value(&mut iter, "--log")?)),
            "--dry-run" => opts.dry_run = true,
            other => return Err(format!("unknown option '{other}' for 'run'")),
        }
    }
    Ok(opts)
}

fn next_value<I>(iter: &mut I, flag: &str) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    let value = iter
        .next()
        .ok_or_else(|| format!("missing value for option '{flag}'"))?;
    if value.is_empty() {
        return Err(format!("empty value for option '{flag}'"));
    }
    Ok(value)
}

pub const HELP_FLAG_SENTINEL: &str = "__HELP__";

pub fn usage() -> &'static str {
    "\
EvoFlix workspace automation (xtask)

USAGE:
  cargo xtask <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  image, prepare   Prepare the FAT EFI System Partition (ESP) directory structure
  run, qemu        Prepare ESP (if needed) and launch QEMU with OVMF UEFI + serial
  help             Print this help message

IMAGE OPTIONS:
  --efi <PATH>       Path to the UEFI bootloader .efi binary
  --kernel <PATH>    Optional path to the kernel ELF to stage at evoflix/kernel.elf
  --esp-dir <PATH>   ESP staging directory (default: target/evoflix/esp)
  --release          Look up default bootloader binary under release profile

RUN OPTIONS:
  --efi <PATH>         Path to UEFI bootloader .efi (or EVOFLIX_EFI)
  --kernel <PATH>      Optional kernel ELF to stage at evoflix/kernel.elf
  --esp-dir <PATH>     ESP staging directory (default: target/evoflix/esp)
  --release            Use release profile default bootloader path
  --ovmf-code <PATH>   Path to OVMF code firmware (or EVOFLIX_OVMF_CODE)
  --ovmf-vars <PATH>   Path to OVMF vars template (or EVOFLIX_OVMF_VARS)
  --reset-nvram        Overwrite writable OVMF_VARS copy from template
  --memory <SIZE>      QEMU guest RAM size (default: 256M)
  --qemu <BIN>         QEMU executable name/path (default: qemu-system-x86_64)
  --kvm                Enable KVM acceleration (-enable-kvm -cpu host)
  --no-display         Disable graphical QEMU window (-display none)
  --headless           Headless CI mode (-display none -serial stdio -monitor none -no-reboot)
  --timeout <SECS>     Terminate QEMU after SECS seconds (headless default: 30s)
  --allow-timeout      Exit 0 when timeout expires (useful for log-capture smoke checks)
  --log <PATH>         Capture serial output to PATH (headless default: target/evoflix/serial.log)
  --dry-run            Print the exact QEMU command without booting
  -- <ARGS...>         Extra arguments forwarded directly to QEMU
"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_image_options() {
        let cmd = parse_args(vec_s(&[
            "image",
            "--efi",
            "build/boot.efi",
            "--kernel",
            "build/kernel.elf",
            "--esp-dir",
            "out/esp",
            "--release",
        ]))
        .expect("should parse image args");

        assert_eq!(
            cmd,
            Command::Image(ImageArgs {
                efi: Some(PathBuf::from("build/boot.efi")),
                kernel: Some(PathBuf::from("build/kernel.elf")),
                esp_dir: Some(PathBuf::from("out/esp")),
                release: true,
            })
        );
    }

    #[test]
    fn parses_headless_run_with_extra_args() {
        let cmd = parse_args(vec_s(&[
            "run",
            "--headless",
            "--timeout",
            "15",
            "--log",
            "out/boot.log",
            "--dry-run",
            "--",
            "-d",
            "int",
        ]))
        .expect("should parse run args");

        match cmd {
            Command::Run(r) => {
                assert!(r.headless);
                assert!(r.no_display);
                assert!(r.dry_run);
                assert_eq!(r.timeout_secs, Some(15));
                assert_eq!(r.log_path, Some(PathBuf::from("out/boot.log")));
                assert_eq!(r.extra_qemu_args, vec_s(&["-d", "int"]));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn rejects_zero_timeout() {
        let err = parse_args(vec_s(&["run", "--timeout", "0"])).unwrap_err();
        assert!(err.contains("positive integer"), "unexpected error: {err}");
    }
}
