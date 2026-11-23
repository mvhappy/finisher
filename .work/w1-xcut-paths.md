# w1-xcut-paths

Goal: Windows 11 rows for #491, #490, #484, #495, #496 (cross-cutting paths and tests).

Status: fixes in; Windows targeted runs pass for them.

Next step: Linux targeted tests, clippy, gates; Codex review; land into sp4c-edit-breadth.

Blockers/questions:
- agent-harness-ask and agent-path-rules still fail on Windows past EPERM: #485 (card spelling), which waits on AG1's open path-rules.ts branch.
- #491's fake_codex part waits on P3b's #449 fix.

Last verification: Windows: fin-node media_inputs, fin-workers sources::, fin-fonts cache, fin-probe --lib, fin cli_render_diag (journal_has_no_path), vitest hooks-* and the #484 files pass.
