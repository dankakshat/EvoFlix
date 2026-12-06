// SPDX-License-Identifier: GPL-2.0-only

use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::ImageArgs;

pub const DEFAULT_BOOTLOADER_NAME: &str = "evoflix-bootloader.efi";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedEsp {
    pub esp_dir: PathBuf,
    pub efi_dest: PathBuf,
    pub kernel_dest: Option<PathBuf>,
}

pub fn default_esp_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join("target").join("evoflix").join("esp")
}

pub fn default_efi_path(workspace_root: &Path, release: bool) -> PathBuf {
    let profile = if release { "release" } else { "debug" };
    workspace_root
        .join("target")
        .join("x86_64-unknown-uefi")
        .join(profile)
        .join(DEFAULT_BOOTLOADER_NAME)
}

pub fn esp_boot_efi_path(esp_dir: &Path) -> PathBuf {
    esp_dir.join("EFI").join("BOOT").join("BOOTX64.EFI")
}

pub fn prepare_esp(workspace_root: &Path, args: &ImageArgs) -> Result<PreparedEsp, String> {
    let esp_dir = args
        .esp_dir
        .clone()
        .unwrap_or_else(|| default_esp_dir(workspace_root));

    let efi_src = resolve_explicit_or_default_efi(workspace_root, args)?;
    if !efi_src.is_file() {
        return Err(missing_efi_error(&efi_src, &esp_boot_efi_path(&esp_dir)));
    }

    stage_files(&esp_dir, &efi_src, args.kernel.as_deref())
}

pub fn ensure_esp_for_run(workspace_root: &Path, args: &ImageArgs) -> Result<PreparedEsp, String> {
    let esp_dir = args
        .esp_dir
        .clone()
        .unwrap_or_else(|| default_esp_dir(workspace_root));
    let staged_efi = esp_boot_efi_path(&esp_dir);

    let explicit_efi = args
        .efi
        .clone()
        .or_else(|| std::env::var_os("EVOFLIX_EFI").map(PathBuf::from));

    if let Some(efi_src) = explicit_efi {
        if !efi_src.is_file() {
            return Err(missing_efi_error(&efi_src, &staged_efi));
        }
        return stage_files(&esp_dir, &efi_src, args.kernel.as_deref());
    }

    let default_efi = default_efi_path(workspace_root, args.release);
    if default_efi.is_file() {
        return stage_files(&esp_dir, &default_efi, args.kernel.as_deref());
    }

    if staged_efi.is_file() {
        let kernel_dest = stage_optional_kernel(&esp_dir, args.kernel.as_deref())?;
        return Ok(PreparedEsp {
            esp_dir,
            efi_dest: staged_efi,
            kernel_dest,
        });
    }

    Err(missing_efi_error(&default_efi, &staged_efi))
}

fn resolve_explicit_or_default_efi(
    workspace_root: &Path,
    args: &ImageArgs,
) -> Result<PathBuf, String> {
    if let Some(path) = &args.efi {
        return Ok(path.clone());
    }
    if let Some(env_path) = std::env::var_os("EVOFLIX_EFI") {
        return Ok(PathBuf::from(env_path));
    }
    Ok(default_efi_path(workspace_root, args.release))
}

fn stage_files(
    esp_dir: &Path,
    efi_src: &Path,
    kernel_src: Option<&Path>,
) -> Result<PreparedEsp, String> {
    let efi_dest = esp_boot_efi_path(esp_dir);
    let boot_dir = efi_dest
        .parent()
        .ok_or_else(|| String::from("failed to resolve EFI/BOOT directory path"))?;

    fs::create_dir_all(boot_dir).map_err(|err| {
        format!(
            "failed to create ESP directory '{}': {err}",
            boot_dir.display()
        )
    })?;

    fs::copy(efi_src, &efi_dest).map_err(|err| {
        format!(
            "failed to copy UEFI bootloader '{}' to '{}': {err}",
            efi_src.display(),
            efi_dest.display()
        )
    })?;

    let kernel_dest = stage_optional_kernel(esp_dir, kernel_src)?;
    Ok(PreparedEsp {
        esp_dir: esp_dir.to_path_buf(),
        efi_dest,
        kernel_dest,
    })
}

fn stage_optional_kernel(
    esp_dir: &Path,
    kernel_src: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let Some(kernel) = kernel_src else {
        return Ok(None);
    };
    if !kernel.is_file() {
        return Err(format!(
            "expected kernel ELF artifact was not found at '{}'",
            kernel.display()
        ));
    }
    let kernel_dir = esp_dir.join("evoflix");
    fs::create_dir_all(&kernel_dir).map_err(|err| {
        format!(
            "failed to create kernel staging directory '{}': {err}",
            kernel_dir.display()
        )
    })?;
    let kernel_dest = kernel_dir.join("kernel.elf");
    fs::copy(kernel, &kernel_dest).map_err(|err| {
        format!(
            "failed to copy kernel ELF '{}' to '{}': {err}",
            kernel.display(),
            kernel_dest.display()
        )
    })?;
    Ok(Some(kernel_dest))
}

fn missing_efi_error(expected_efi: &Path, staged_efi: &Path) -> String {
    format!(
        "missing expected UEFI bootloader artifact: '{}' was not found (and no staged image exists at '{}').\n\
         Pass --efi <PATH> (or set EVOFLIX_EFI) or stage one with 'cargo xtask image --efi <PATH>'.\n\
         Note: EvoFlix bootloader and kernel code are added in Milestone 1.",
        expected_efi.display(),
        staged_efi.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unique_temp_dir;

    #[test]
    fn errors_clearly_when_expected_efi_missing() {
        let root = unique_temp_dir("missing-efi");
        let args = ImageArgs {
            efi: Some(root.join("nonexistent.efi")),
            ..ImageArgs::default()
        };

        let err = prepare_esp(&root, &args).unwrap_err();
        assert!(err.contains("missing expected UEFI bootloader artifact"));
        assert!(err.contains("nonexistent.efi"));

        let run_err = ensure_esp_for_run(&root, &ImageArgs::default()).unwrap_err();
        assert!(run_err.contains("missing expected UEFI bootloader artifact"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn prepares_fat_esp_directory_structure() {
        let root = unique_temp_dir("stage-esp");
        let src_efi = root.join("dummy-boot.efi");
        let src_kernel = root.join("dummy-kernel.elf");
        fs::write(&src_efi, b"EFI_STUB").expect("write dummy efi");
        fs::write(&src_kernel, b"ELF_STUB").expect("write dummy kernel");

        let esp_dir = root.join("esp");
        let prepared = prepare_esp(
            &root,
            &ImageArgs {
                efi: Some(src_efi),
                kernel: Some(src_kernel),
                esp_dir: Some(esp_dir.clone()),
                release: false,
            },
        )
        .expect("prepare ESP layout");

        assert_eq!(
            prepared.efi_dest,
            esp_dir.join("EFI").join("BOOT").join("BOOTX64.EFI")
        );
        assert_eq!(fs::read(&prepared.efi_dest).unwrap(), b"EFI_STUB");
        let kernel_dest = prepared.kernel_dest.expect("kernel staged");
        assert_eq!(kernel_dest, esp_dir.join("evoflix").join("kernel.elf"));
        assert_eq!(fs::read(&kernel_dest).unwrap(), b"ELF_STUB");

        let _ = fs::remove_dir_all(root);
    }
}
