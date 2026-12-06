# EvoFlix status audit

Snapshot date: 2026-12-06
Upstream `main`: `4a4fa21` (merge of PR #3)

This file records what the repository actually contains, what was missing
against the project plan and `docs/ROADMAP.md`, and the order in which the
remaining work should land. It is a status snapshot, not an architecture
document; RFC 0001 and the roadmap remain authoritative for design intent.

## What is in upstream `main` today

| Area | State | Evidence |
| --- | --- | --- |
| Project contract | Complete | `README.md`, `CONTRIBUTING.md`, `LICENSE` (GPL-2.0-only), `docs/RFC/0001-system-architecture.md`, `docs/ABI.md`, `docs/DECISIONS.md`, `docs/ROADMAP.md`, PR/task templates |
| Workspace + target config (PR #1) | Complete | Edition 2024 workspace, 5 members (`abi`, `bootloader`, `kernel`, `userland`, `xtask`), shared lints (`unsafe_code = "deny"`, Clippy `all`), `panic = "abort"`, custom `targets/x86_64-evoflix-kernel.json`, `cargo check-kernel` alias, committed `Cargo.lock` |
| Dev environment + CI (PR #2) | Complete | `rust-toolchain.toml` pins `nightly-2026-12-06` (components `rustfmt`, `clippy`, `rust-src`, `llvm-tools`; targets `x86_64-unknown-none`, `x86_64-unknown-uefi`), WSL2 guide in `docs/development.md`, CI runs fmt/clippy/check/test; last two main runs are green |
| QEMU runner (PR #3, roadmap #5) | Complete as tooling | `evoflix-xtask`: FAT ESP staging (`image`), OVMF discovery/writable-vars copy, QEMU command construction with headless serial + timeout + log capture (`run`), 10 unit tests. CI exercises it with a dummy `.efi` and `--dry-run` only |
| `abi` crate | Was a stub upstream | One constant only (`ABI_CRATE_VERSION`); BootInfo types were explicitly deferred to “a dedicated ABI task” |
| `bootloader`, `kernel`, `userland` crates | Placeholders | Each is a 6-line `no_std` lib exporting one version constant. No entry points, no binary crates, no hardware code |

GitHub housekeeping: no issues or milestones exist yet, and labels are
still GitHub’s defaults (no subsystem labels). All work so far arrived as
PRs #1–#3.

## Divergence found and fixed in this workspace

This workspace held an independently built, divergent subset (edition 2021,
resolver 2, `abi`-only member list, its own CI/docs) containing the one
piece upstream lacked: a full BootInfo ABI implementation with tests.
That implementation has now been integrated into the synced upstream tree
(edition 2024, workspace lints, `ABI_CRATE_VERSION` kept for the existing
placeholder crates) with its layout/validation tests, and `docs/ABI.md`
gained the BootInfo v1 specification. Upstream `main` is the source of
truth for the other models’ work; do not rebuild the toolchain/workspace
from the old local subset.

## What is missing against the plan

Roadmap Milestone 1 (bootable kernel), in order:

- **#4 UEFI bootloader serial/console smoke test — in PR #4, CI rescued
  here.** Antigravity’s PR implements a real `.efi` (uefi-crate entry,
  UEFI console + COM1 serial `EVOFLIX_BOOTLOADER_READY`, stall halt),
  but its CI failed at `cargo check --workspace` and would then have
  failed Clippy (see slice 2 below). Both failures are fixed in this
  workspace; the QEMU boot assertion remains to be re-run in CI.
- **#6 Versioned BootInfo crate — present in this workspace, not yet
  upstream.** Needs to land as its own PR adapted to the merged workspace
  (done here; pending push).
- **#7 Kernel ELF loading and controlled handoff — implemented here,
  boot verification pending.** The bootloader now parses the kernel
  ELF64 (strict PT_LOAD validation in `bootloader/src/elf.rs`), loads
  its segments at their linked addresses from the ESP, collects the
  framebuffer and firmware tables, builds a validated `BootInfo`
  (`bootloader/src/memory_map.rs` maps UEFI types), calls
  `exit_boot_services`, and jumps to the kernel entry. The kernel
  (`kernel/src/main.rs`, `kernel/linker.ld`, linked at 1 MiB) copies
  and validates `BootInfo` before trusting it and prints
  `EVOFLIX_KERNEL_ALIVE`. Host tests and both cross-builds pass; the
  headless QEMU boot assertion in CI is the remaining proof.
- **#8 CPU exceptions / serial crash reports — implemented here.**
  `kernel/src/arch.rs` installs a 256-entry IDT with assembly stubs
  for vectors 0–31 (normalized error-code stack, register save,
  realigned call into Rust), reports every exception over COM1 with
  name/error/RIP/CS/RFLAGS, resumes only after #BP, and halts on
  faults. The boot path self-tests it with a deliberate `int3`.
  CI greps the serial log for the exception report.
- **#9 Physical frames, paging, heap — allocator + heap + activation
  done; higher-half pending.** `kernel/src/frame_allocator.rs` is a
  bitmap allocator seeded from usable `BootInfo` ranges (host tested);
  `kernel/src/heap.rs` is a bump heap over allocator frames wired as
  the Rust global allocator. Paging is activated with a 1 GiB
  identity huge-page map (`kernel/src/paging.rs`), then the kernel
  switches to a stack on owned frames. Still missing: the
  higher-half link address and fine-grained mappings, a free-capable
  allocator, and unmapping the identity region.

Milestone 2 (execution) — all missing: timer/interrupts, scheduler,
kernel threads, user processes, address-space isolation, syscall ABI
(needs an RFC before it becomes a public interface), native ELF loader,
initramfs/init, serial shell.

Milestone 3 (usable developer system) — all missing: virtio block/net
drivers, PCI, VFS/filesystem, pipes/handles, Ethernet→TCP/DNS stack,
native SDK and applications.

Milestone 4 (growth) — all missing: QEMU integration assertions, fuzzing,
SMP, GUI/USB/audio, self-hosting.

Cross-cutting gaps worth noting:

- CI now boots the real bootloader + kernel under QEMU/OVMF headless
  and greps the serial log for both ready markers (the earlier
  dummy-`.efi` dry-run step is retained for the runner itself). There
  is still no real disk-image artifact — `xtask image` stages an ESP
  *directory* that QEMU mounts with `fat:rw:`, rather than writing an
  `.img` with GPT/FAT.
- `unsafe_code = "deny"` at workspace level is handled with scoped,
  justified `#[allow(unsafe_code)]` at the remaining raw boundaries:
  the bootloader entry shim, kernel segment loading/jump, the kernel
  `_start` symbol, COM1 port I/O, and the `BootInfo` copy. Wider
  unsafe (paging activation, IDT) still needs the same treatment,
  function by function.
- The documented `cargo check-kernel` command was broken on the pinned
  nightly (`.json` specs need `-Zjson-target-spec`; the spec also used
  string widths, a `rust-lld` linker flavor, and a `+soft-float` target
  feature that this nightly rejects). The alias and
  `targets/x86_64-evoflix-kernel.json` have been corrected in this
  workspace. With those fixes the spec loads and Cargo proceeds into
  building `core` for the custom target; on this Windows host the
  `-Zbuild-std` build scripts then fail to link (no MSVC linker/SDK in
  PATH), so the remaining verification belongs to WSL2/CI where a host
  linker is present.
- This Windows host has no WSL2, QEMU, OVMF, or Windows SDK, so boots
  cannot be verified locally yet; the WSL2/CI path in
  `docs/development.md` is the verified route.
- Release acceptance (boot, network, persistent files, isolated native
  programs, scripted shell tests in QEMU) is entirely ahead of us.

## Recommended next slices (one PR each)

1. **Land the BootInfo ABI** (this workspace): `abi/` + `docs/ABI.md`.
2. **#4 Bootloader smoke test — Antigravity PR #4, rescued here:**
   Antigravity’s PR #4 (`task/4-uefi-bootloader-smoke`) built a real UEFI
   smoke binary with the `uefi` crate, but CI failed at
   `cargo check --workspace`: `boot::are_boot_services_active()` is
   crate-private in uefi 0.41 (E0603). Fixing that exposed a second
   failure at the Clippy step: the bin’s `#[panic_handler]` duplicates
   std’s under `--all-targets` test builds (E0152), fixed with
   `#[cfg(not(test))]`. Both fixes are integrated in this workspace
   (the smoke binary never exits boot services, so a plain
   `boot::stall` loop is its correct halt); fmt/check/clippy/test and
   the `.efi` build pass locally. The remaining CI step — actually
   booting under QEMU/OVMF and grepping the serial log — still needs
   the rerun after these fixes are pushed to the PR branch.
3. **#7 Kernel loading + handoff — implemented in this workspace:**
   kernel linker script/entry, bootloader ELF segment loading from the
   ESP, `ExitBootServices`, BootInfo copy + `validate()`, kernel prints
   a serial “alive” line and its first frame allocation. Remaining
   proof is the QEMU boot rerun (locally and in CI).
4. **#9 Memory activation — implemented in this workspace:** page
   tables built from the frame allocator, CR3 switched to a 1 GiB
   identity huge-page map, kernel stack moved onto owned frames, bump
   heap live. Next within #9: higher-half mappings and a
   free-capable allocator, with the identity region unmapped last.
5. **#8 Exceptions — implemented in this workspace:** minimal IDT/stubs
   with serial crash reports; deliberate `int3` self-test in the boot
   path, grepped by CI.
6. Then Milestone 2 in roadmap order — timer/scheduler, syscall RFC,
   user-mode loader/isolation, initramfs + shell — followed by
   Milestone 3 drivers/networking, updating this file as each lands.
