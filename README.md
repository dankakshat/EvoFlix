# EvoFlix

EvoFlix is an independent operating system written from scratch. It is not a Linux distribution, kernel fork, or Linux-compatible operating system.

The first release target is a native x86-64 developer system that boots under UEFI in QEMU, provides a serial shell, runs isolated native applications, uses persistent storage, and supports virtio networking.

## Project rules

- Read [the architecture RFC](docs/RFC/0001-system-architecture.md), [ABI policy](docs/ABI.md), and [decisions log](docs/DECISIONS.md) before proposing code.
- One issue = one focused pull request. Never push directly to `main`.
- Any public interface change requires an RFC and a versioning plan.
- EvoFlix is GPL-2.0-only. New source files must carry `SPDX-License-Identifier: GPL-2.0-only`.

## Status

The project is in its bootstrap stage. No kernel implementation has been accepted yet; begin with the ordered work in [the roadmap](docs/ROADMAP.md).

## Documentation

- [Architecture](docs/RFC/0001-system-architecture.md)
- [Native ABI policy](docs/ABI.md)
- [Accepted decisions](docs/DECISIONS.md)
- [Roadmap and dependency order](docs/ROADMAP.md)
- [How to contribute](CONTRIBUTING.md)
