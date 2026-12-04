# fu-228-win-e

- Goal: fix the remaining Windows CI reds of #228 (run 47244873273, job 144745464733; Rust + Vitest), excluding the cliHome guard (fu-228-win-root) and fu-228-win-d items. Not security work.
- Status: Neon draft verified and reviewed (Opus, claude-oleh: LAND; optional doc note on the Windows no-follow emulation applied). Submitted to land without --task (fu-228-win-root closes #228).
- Next step: land wait; then a fresh Windows CI run decides what of #228 is left (the run predates fu-228-win-c/d).
- Blockers: none.
- Last verification (pc-worker, 2026-12-04): fin-store compact_cleanup 9/9; fin-errors raised 4/4; clippy -p fin-store --tests -D warnings; vitest customise-rpc, agent-claude-detect, plugins-review, agent-child-resume, agent-rpc, project-list 193/193; gates --fast pass.
