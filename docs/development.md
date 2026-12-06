# EvoFlix Development Setup (WSL2 & Rust)

EvoFlix targets `x86_64` under UEFI and QEMU. Windows contributors should build and run EvoFlix inside **WSL2 (Ubuntu)** so local builds, QEMU/OVMF runs, and GitHub Actions CI behave consistently.

## Prerequisites (Windows host)

- Windows 10 (build 19041+) or Windows 11 with hardware virtualization enabled in firmware (BIOS/UEFI).
- Administrator PowerShell access to enable WSL2 if it is not already installed.

## 1. Install WSL2 and Ubuntu

Open **PowerShell as Administrator** and run:

```powershell
wsl --install -d Ubuntu-24.04
```

Restart Windows if prompted, complete the initial Ubuntu username/password prompt, and verify from PowerShell that your distribution is using WSL version 2:

```powershell
wsl --list --verbose
```

## 2. Clone inside the WSL2 Linux filesystem

Open your **Ubuntu (WSL2)** terminal and clone inside your Linux home directory (avoid `/mnt/c/...`, which has significantly slower I/O for Cargo builds and different file permission semantics):

```bash
mkdir -p ~/src
cd ~/src
git clone https://github.com/dankakshat/EvoFlix.git
cd EvoFlix
git config core.autocrlf input
```

## 3. Install system dependencies in WSL2

Update apt and install the base build tools, QEMU x86-64 emulator, UEFI firmware (`ovmf`), and FAT filesystem tools:

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential \
  curl \
  git \
  pkg-config \
  qemu-system-x86 \
  ovmf \
  mtools
```

## 4. Install Rust (`rustup`) and the pinned toolchain

Install `rustup` inside WSL2 (even if Rust is already installed on Windows):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
```

From the repository root, inspect the toolchain; `rustup` reads [`rust-toolchain.toml`](../rust-toolchain.toml) and automatically installs the pinned nightly compiler (`nightly-2026-12-06`), required components (`rustfmt`, `clippy`, `rust-src`, `llvm-tools`), and bare-metal/UEFI targets (`x86_64-unknown-none`, `x86_64-unknown-uefi`):

```bash
cd ~/src/EvoFlix
rustup show
```

Verify the active tools:

```bash
rustc --version
cargo --version
rustup target list --installed
```

## 5. Cargo workspace and target configuration

- [`Cargo.toml`](../Cargo.toml) defines the workspace root (`resolver = "3"`, GPL-2.0-only metadata, and shared workspace lints).
- [`.cargo/config.toml`](../.cargo/config.toml) configures the bare-metal target (`[target.x86_64-unknown-none]`) with `rust-lld`, frame pointers, a static relocation model, and `kernel/linker.ld` (the kernel is linked at 1 MiB and entered under the UEFI identity map for now), plus `[target.x86_64-unknown-uefi]` for the UEFI bootloader.
- `build.target` is intentionally left at the host default so host tools (`evoflix-xtask`) and host unit tests build normally when running `cargo check --workspace`. Bare-metal crates specify `--target x86_64-unknown-none` or `--target x86_64-unknown-uefi`.
- [`targets/x86_64-evoflix-kernel.json`](../targets/x86_64-evoflix-kernel.json) is the initial freestanding kernel target. Run `cargo check-kernel` from WSL2 to validate its `no_std` placeholder.

## 6. Verification commands

Run workspace metadata, formatting, lint, and test commands before opening a pull request:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo test --workspace
```

## 7. QEMU, UEFI firmware (OVMF), and headless serial runs

EvoFlix uses `cargo xtask` (defined in [`xtask/`](../xtask)) to stage a FAT EFI System Partition (ESP) directory and launch QEMU with OVMF UEFI firmware and serial output on the host terminal.

### Obtaining and configuring OVMF on WSL2

On Ubuntu/Debian under WSL2, install QEMU and the OVMF UEFI firmware package:

```bash
sudo apt-get update
sudo apt-get install -y qemu-system-x86 ovmf mtools
```

Verify the firmware files exist:

```bash
ls -l /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_VARS_4M.fd
```

`cargo xtask run` automatically searches standard Linux/WSL2 OVMF locations:
1. `/usr/share/OVMF/OVMF_CODE_4M.fd` + `/usr/share/OVMF/OVMF_VARS_4M.fd` (Ubuntu 22.04/24.04 default)
2. `/usr/share/OVMF/OVMF_CODE.fd` + `/usr/share/OVMF/OVMF_VARS.fd`
3. `/usr/share/edk2/x64/OVMF_CODE.4m.fd` + `/usr/share/edk2/x64/OVMF_VARS.4m.fd`
4. `/usr/share/edk2-ovmf/x64/OVMF_CODE.fd` + `/usr/share/edk2-ovmf/x64/OVMF_VARS.fd`
5. `/usr/share/ovmf/OVMF.fd` / `/usr/share/OVMF/OVMF.fd`

If OVMF is installed elsewhere (for example, a custom Windows/WSL2 build), override discovery with CLI flags or environment variables:

```bash
export EVOFLIX_OVMF_CODE=/path/to/OVMF_CODE.fd
export EVOFLIX_OVMF_VARS=/path/to/OVMF_VARS.fd
```

To preserve system firmware files, `xtask` copies `OVMF_VARS` to `target/evoflix/OVMF_VARS.fd` before launching QEMU. Pass `--reset-nvram` to refresh that writable copy from the template.

### Preparing the FAT EFI directory (`cargo xtask image`)

Stage a UEFI bootloader binary into `target/evoflix/esp/EFI/BOOT/BOOTX64.EFI` (and optionally a kernel ELF at `target/evoflix/esp/evoflix/kernel.elf`):

```bash
cargo xtask image --efi path/to/evoflix-bootloader.efi
# Optional kernel ELF staging:
cargo xtask image --efi path/to/evoflix-bootloader.efi --kernel path/to/kernel.elf
```

If `--efi` is omitted, `xtask` looks for `target/x86_64-unknown-uefi/debug/evoflix-bootloader.efi` (or `release` with `--release`). When no expected EFI artifact exists yet, `xtask` exits with an explicit error.

### Running QEMU with serial output (`cargo xtask run`)

- **Dry-run (print the exact QEMU command without booting):**

  ```bash
  cargo xtask run --efi path/to/evoflix-bootloader.efi --dry-run
  ```

- **Interactive terminal run (serial console on host stdio; press `Ctrl-A` then `X` to exit QEMU):**

  ```bash
  cargo xtask run
  ```

- **Headless CI-friendly run (no display, `-serial stdio`, `-no-reboot`, timeout, and captured serial log):**

  ```bash
  cargo xtask run --headless --timeout 30 --log target/evoflix/serial.log
  ```

  Add `--kvm` if nested virtualization is enabled and `/dev/kvm` is accessible inside WSL2.

### Building and booting the EvoFlix UEFI bootloader

Build the UEFI bootloader `.efi` binary for `x86_64-unknown-uefi`:

```bash
cargo build -p evoflix-bootloader --target x86_64-unknown-uefi
```

This produces `target/x86_64-unknown-uefi/debug/evoflix-bootloader.efi`. Build the kernel ELF (static, linked at 1 MiB by `kernel/linker.ld`) for `x86_64-unknown-none`:

```bash
cargo build -p evoflix-kernel --target x86_64-unknown-none
```

Run both in headless QEMU using the existing OVMF/`xtask` runner. The bootloader loads `evoflix/kernel.elf` from the ESP, builds the versioned `BootInfo`, exits boot services, and jumps to the kernel:

```bash
cargo xtask run --efi target/x86_64-unknown-uefi/debug/evoflix-bootloader.efi --kernel target/x86_64-unknown-none/debug/evoflix-kernel --headless --timeout 15 --allow-timeout
```

The serial output (echoed to stdout and saved to `target/evoflix/serial.log`) contains `EVOFLIX_BOOTLOADER_READY` followed by `EVOFLIX_KERNEL_ALIVE`, the kernel's memory-map report, and its first frame allocation.

## 8. Contribution rules reminder

Before writing code, review [`CONTRIBUTING.md`](../CONTRIBUTING.md), [`docs/RFC/0001-system-architecture.md`](RFC/0001-system-architecture.md), [`docs/ABI.md`](ABI.md), and [`docs/DECISIONS.md`](DECISIONS.md):

- Work on a dedicated branch (`task/<issue-number>-<short-name>`), never push directly to `main`.
- Add `// SPDX-License-Identifier: GPL-2.0-only` to all new source files.
- Keep each PR strictly scoped to its assigned issue and allowed paths.

## Troubleshooting (WSL2)

- **Windows `cargo.exe` shadows WSL2 `cargo`:** Run `which cargo rustc`. If it points under `/mnt/c/`, verify `source "$HOME/.cargo/env"` is in `~/.bashrc` or `~/.profile` and `$HOME/.cargo/bin` appears before `/mnt/c/...` in `$PATH`.
- **Line-ending diffs (`CRLF` vs `LF`):** Ensure `git config core.autocrlf input` is set inside WSL2.
- **Slow incremental builds:** Confirm `pwd` is under `/home/<user>/...` rather than `/mnt/c/...`.
