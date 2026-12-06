// SPDX-License-Identifier: GPL-2.0-only

use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_WSL_OVMF_CODE: &str = "/usr/share/OVMF/OVMF_CODE_4M.fd";
pub const DEFAULT_WSL_OVMF_VARS: &str = "/usr/share/OVMF/OVMF_VARS_4M.fd";

const SPLIT_OVMF_CANDIDATES: &[(&str, &str)] = &[
    (
        "/usr/share/OVMF/OVMF_CODE_4M.fd",
        "/usr/share/OVMF/OVMF_VARS_4M.fd",
    ),
    (
        "/usr/share/OVMF/OVMF_CODE.fd",
        "/usr/share/OVMF/OVMF_VARS.fd",
    ),
    (
        "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
        "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
    ),
    (
        "/usr/share/edk2-ovmf/x64/OVMF_CODE.fd",
        "/usr/share/edk2-ovmf/x64/OVMF_VARS.fd",
    ),
    (
        "/usr/share/qemu/ovmf-x86_64-code.bin",
        "/usr/share/qemu/ovmf-x86_64-vars.bin",
    ),
];

const COMBINED_OVMF_CANDIDATES: &[&str] = &["/usr/share/ovmf/OVMF.fd", "/usr/share/OVMF/OVMF.fd"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OvmfFirmware {
    pub code: PathBuf,
    pub vars_template: Option<PathBuf>,
    pub is_placeholder: bool,
}

pub fn default_writable_vars_path(workspace_root: &Path) -> PathBuf {
    workspace_root
        .join("target")
        .join("evoflix")
        .join("OVMF_VARS.fd")
}

pub fn resolve_ovmf(
    code_override: Option<&Path>,
    vars_override: Option<&Path>,
    dry_run: bool,
) -> Result<OvmfFirmware, String> {
    let env_code = std::env::var_os("EVOFLIX_OVMF_CODE").map(PathBuf::from);
    let env_vars = std::env::var_os("EVOFLIX_OVMF_VARS").map(PathBuf::from);

    let code_explicit = code_override.map(Path::to_path_buf).or(env_code);
    let vars_explicit = vars_override.map(Path::to_path_buf).or(env_vars);

    if let Some(code_path) = code_explicit {
        if !code_path.is_file() {
            return Err(format!(
                "OVMF code firmware was not found at '{}'. See docs/development.md for WSL2 OVMF setup.",
                code_path.display()
            ));
        }
        let vars_template = match vars_explicit {
            Some(vars_path) => {
                if !vars_path.is_file() {
                    return Err(format!(
                        "OVMF vars template was not found at '{}'.",
                        vars_path.display()
                    ));
                }
                Some(vars_path)
            }
            None => infer_sibling_vars(&code_path),
        };
        return Ok(OvmfFirmware {
            code: code_path,
            vars_template,
            is_placeholder: false,
        });
    }

    if vars_explicit.is_some() {
        return Err(String::from(
            "--ovmf-vars (or EVOFLIX_OVMF_VARS) requires --ovmf-code (or EVOFLIX_OVMF_CODE).",
        ));
    }

    if let Some(found) = discover_system_ovmf() {
        return Ok(found);
    }

    if dry_run {
        eprintln!(
            "[warn] OVMF firmware not found on this host; dry-run uses default WSL2 path '{DEFAULT_WSL_OVMF_CODE}'."
        );
        return Ok(OvmfFirmware {
            code: PathBuf::from(DEFAULT_WSL_OVMF_CODE),
            vars_template: Some(PathBuf::from(DEFAULT_WSL_OVMF_VARS)),
            is_placeholder: true,
        });
    }

    Err(format!(
        "OVMF UEFI firmware was not found in standard paths (for example '{DEFAULT_WSL_OVMF_CODE}').\n\
         On WSL2/Ubuntu, install it with: sudo apt-get install -y ovmf\n\
         Or specify paths explicitly via --ovmf-code <PATH> / EVOFLIX_OVMF_CODE (see docs/development.md)."
    ))
}

pub fn prepare_writable_vars(
    firmware: &OvmfFirmware,
    workspace_root: &Path,
    reset_nvram: bool,
    dry_run: bool,
) -> Result<Option<PathBuf>, String> {
    if firmware.vars_template.is_none() {
        return Ok(None);
    }

    let writable = default_writable_vars_path(workspace_root);
    if dry_run || firmware.is_placeholder {
        return Ok(Some(writable));
    }

    let template = firmware
        .vars_template
        .as_ref()
        .ok_or_else(|| String::from("missing OVMF vars template"))?;

    if reset_nvram || !writable.is_file() {
        if let Some(parent) = writable.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "failed to create directory '{}' for OVMF_VARS: {err}",
                    parent.display()
                )
            })?;
        }
        fs::copy(template, &writable).map_err(|err| {
            format!(
                "failed to copy OVMF vars template '{}' to '{}': {err}",
                template.display(),
                writable.display()
            )
        })?;
    }

    Ok(Some(writable))
}

fn discover_system_ovmf() -> Option<OvmfFirmware> {
    for (code, vars) in SPLIT_OVMF_CANDIDATES {
        let code_path = Path::new(code);
        let vars_path = Path::new(vars);
        if code_path.is_file() && vars_path.is_file() {
            return Some(OvmfFirmware {
                code: code_path.to_path_buf(),
                vars_template: Some(vars_path.to_path_buf()),
                is_placeholder: false,
            });
        }
        if code_path.is_file() {
            return Some(OvmfFirmware {
                code: code_path.to_path_buf(),
                vars_template: None,
                is_placeholder: false,
            });
        }
    }

    for combined in COMBINED_OVMF_CANDIDATES {
        let path = Path::new(combined);
        if path.is_file() {
            return Some(OvmfFirmware {
                code: path.to_path_buf(),
                vars_template: None,
                is_placeholder: false,
            });
        }
    }

    None
}

fn infer_sibling_vars(code_path: &Path) -> Option<PathBuf> {
    let file_name = code_path.file_name()?.to_str()?;
    let vars_name = if file_name.contains("CODE") {
        file_name.replace("CODE", "VARS")
    } else if file_name.contains("code") {
        file_name.replace("code", "vars")
    } else {
        return None;
    };
    let candidate = code_path.with_file_name(vars_name);
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unique_temp_dir;

    #[test]
    fn explicit_missing_ovmf_errors_even_on_dry_run() {
        let err = resolve_ovmf(
            Some(Path::new("/definitely/missing/OVMF_CODE.fd")),
            None,
            true,
        )
        .unwrap_err();
        assert!(err.contains("OVMF code firmware was not found"));
    }

    #[test]
    fn infers_sibling_vars_and_copies_writable_nvram() {
        let root = unique_temp_dir("sibling-vars");
        let fw_dir = root.join("fw");
        fs::create_dir_all(&fw_dir).expect("create fw dir");
        let code = fw_dir.join("OVMF_CODE_4M.fd");
        let vars = fw_dir.join("OVMF_VARS_4M.fd");
        fs::write(&code, b"CODE").expect("write code");
        fs::write(&vars, b"VARS").expect("write vars");

        let fw = resolve_ovmf(Some(&code), None, false).expect("resolve explicit ovmf");
        assert_eq!(fw.code, code);
        assert_eq!(fw.vars_template, Some(vars));
        assert!(!fw.is_placeholder);

        let writable = prepare_writable_vars(&fw, &root, false, false)
            .expect("copy writable vars")
            .expect("vars path present");
        assert_eq!(fs::read(&writable).unwrap(), b"VARS");

        let _ = fs::remove_dir_all(root);
    }
}
