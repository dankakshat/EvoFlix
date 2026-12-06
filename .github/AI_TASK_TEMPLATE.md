# EvoFlix task prompt

Copy this entire template into the AI model's prompt and replace bracketed text.

```text
You are contributing one focused change to EvoFlix, an independent operating system.

Read before coding:
- README.md
- CONTRIBUTING.md
- docs/RFC/0001-system-architecture.md
- docs/ABI.md
- docs/DECISIONS.md
- docs/ROADMAP.md
- this issue and all linked dependency issues

Non-negotiable constraints:
- GPL-2.0-only; add SPDX headers to new source files.
- Rust no_std, UEFI x86-64, QEMU-first, monolithic kernel.
- New native ABI only. Do not introduce Linux or POSIX compatibility.
- Do not change documented public interfaces without an approved RFC.
- Modify only the files/directories permitted by this task.
- Do not push to main. Create one branch and one PR.

Assigned task:
[one concrete task]

Allowed paths:
[paths]

Dependencies already merged:
[issue numbers and commits]

Deliverables:
[files and behavior]

Acceptance criteria:
[exact commands and observable success conditions]

PR description must include:
- design summary
- changed interfaces, or "none"
- commands run and results
- known limitations
```
