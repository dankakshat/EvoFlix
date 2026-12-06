// SPDX-License-Identifier: GPL-2.0-only

mod cli;
mod image;
mod ovmf;
mod qemu;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cli::{Command, HELP_FLAG_SENTINEL, parse_args, usage};
use image::prepare_esp;
use qemu::execute_run;

fn workspace_root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| String::from("failed to resolve workspace root from xtask directory"))
}

fn run() -> Result<(), String> {
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(cmd) => cmd,
        Err(msg) if msg == HELP_FLAG_SENTINEL => {
            print!("{}", usage());
            return Ok(());
        }
        Err(err) => return Err(err),
    };

    let root = workspace_root()?;
    match command {
        Command::Help => {
            print!("{}", usage());
            Ok(())
        }
        Command::Image(args) => {
            let prepared = prepare_esp(&root, &args)?;
            println!(
                "Prepared FAT ESP directory at '{}' (bootloader: '{}')",
                prepared.esp_dir.display(),
                prepared.efi_dest.display()
            );
            if let Some(kernel) = prepared.kernel_dest {
                println!("Staged kernel ELF at '{}'", kernel.display());
            }
            Ok(())
        }
        Command::Run(args) => execute_run(&root, &args),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
pub(crate) fn unique_temp_dir(label: &str) -> PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("evoflix-{label}-{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}
