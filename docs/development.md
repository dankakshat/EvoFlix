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

- [`Cargo.toml`](../Cargo.toml) defines the workspace root (`resolver = "2"`, GPL-2.0-only metadata, and shared workspace lints).
- [`.cargo/config.toml`](../.cargo/config.toml) configures the future bare-metal target (`[target.x86_64-unknown-none]`) with `rust-lld`, `code-model=kernel`, and frame pointers enabled, plus `[target.x86_64-unknown-uefi]` for the UEFI bootloader.
- `build.target` is intentionally left at the host default so host tools (`xtask`) and host unit tests build normally when running `cargo check --workspace`. Bare-metal crates specify `--target x86_64-unknown-none` or `--target x86_64-unknown-uefi`.

## 6. Verification commands

Run workspace metadata, formatting, and check commands before opening a pull request:

```bash
cargo metadata --no-deps --format-version 1
cargo fmt --check
cargo check --workspace
```

> **Note on the Milestone 0 baseline:** While `members = []` in `Cargo.toml` (before the first host crate or `xtask` is added), Cargo rejects `cargo fmt --check` (`Failed to find targets`) and `cargo check --workspace` (`the workspace has no members`). Once the first crate is registered, both commands run unconditionally in CI and locally.

## 7. Contribution rules reminder

Before writing code, review [`CONTRIBUTING.md`](../CONTRIBUTING.md), [`docs/RFC/0001-system-architecture.md`](RFC/0001-system-architecture.md), [`docs/ABI.md`](ABI.md), and [`docs/DECISIONS.md`](DECISIONS.md):

- Work on a dedicated branch (`task/<issue-number>-<short-name>`), never push directly to `main`.
- Add `// SPDX-License-Identifier: GPL-2.0-only` to all new source files.
- Keep each PR strictly scoped to its assigned issue and allowed paths.

## Troubleshooting (WSL2)

- **Windows `cargo.exe` shadows WSL2 `cargo`:** Run `which cargo rustc`. If it points under `/mnt/c/`, verify `source "$HOME/.cargo/env"` is in `~/.bashrc` or `~/.profile` and `$HOME/.cargo/bin` appears before `/mnt/c/...` in `$PATH`.
- **Line-ending diffs (`CRLF` vs `LF`):** Ensure `git config core.autocrlf input` is set inside WSL2.
- **Slow incremental builds:** Confirm `pwd` is under `/home/<user>/...` rather than `/mnt/c/...`.
