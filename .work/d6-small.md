# d6-small

## Goal
Land the 6D fixes for #239, #274, #225, #282, #271 on integration.

## Status
- All five fixed; Codex review: #274, #225, #282, #271 fixed; #239 blocker (array-form number
  slots skipped the per-slot check) fixed test-first in 08e8f5d6e; optional nits done.

## Next step
- Land after sp6f-r and sp6b2 (re-merge, rerun the affected tests), close the five issues.

## Blockers/questions
- None.

## Last verification
- 2026-11-20 CET: fin-workers media_template_check 10/10, media_lottie 14/14,
  media_svgs replay_reads_check_files_only_when_trusted_without_gpu ok.
- 2026-11-20 CET full set on integration 1b41706a7+: cargo workspace (fin rerun after build:test),
  clippy, vitest 5702/5736 (32 skipped), gates 42/42: green.
