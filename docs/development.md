# EvoFlix development environment

## Supported host

The initial supported host is Windows with WSL2. Use a Linux distribution in WSL2 and install Rust through `rustup`. The repository pins its toolchain in `rust-toolchain.toml`; running Cargo in the repository downloads or selects that pinned toolchain.

Install the host prerequisites:

```sh
sudo apt update
sudo apt install build-essential qemu-system-x86 ovmf
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Reload the shell, clone EvoFlix, then run the baseline verification:

```sh
cargo fmt --check
cargo check --workspace
```

## Target layout

- `targets/x86_64-evoflix-kernel.json` defines the freestanding kernel target.
- `bootloader`, `kernel`, `abi`, and `userland` are currently `no_std` placeholders.
- `xtask` is a normal host utility crate and will later build boot images and run QEMU.

Check the kernel placeholder against the freestanding target:

```sh
cargo check-kernel
```

The target uses Cargo's nightly `build-std` support to compile `core` and `compiler_builtins` from the pinned `rust-src` component. It intentionally defines no boot protocol, entry point, UEFI call, or hardware driver; those belong to later roadmap tasks.
