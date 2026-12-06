# Contributing to EvoFlix

## Before coding

Read `README.md`, `docs/RFC/0001-system-architecture.md`, `docs/ABI.md`,
`docs/DECISIONS.md`, and the assigned issue including its dependencies.

## Pull-request rules

1. Create a branch named `task/<issue-number>-<short-name>`.
2. Implement only the assigned issue. Do not bundle cleanup or unrelated design work.
3. Do not alter a documented ABI, crate boundary, boot contract, or subsystem ownership without an approved RFC.
4. Include tests, the commands used to run them, and a short design note in the PR description.
5. A different contributor or model reviews every PR before merge.
6. Squash merge only after CI passes. `main` must remain bootable once boot support exists.

## Required AI-agent prompt

Use `.github/AI_TASK_TEMPLATE.md` as the opening instruction for every external coding model. Supply exactly one issue after the `Assigned task` heading.

## Licensing

All original source, documentation, and tests are GPL-2.0-only unless an approved third-party notice says otherwise. Add `SPDX-License-Identifier: GPL-2.0-only` to new source files.
