# p3b-fix-sandbox-win (lane p3b handoff, 2026-12-04)

## Goal
- Land 0608dfe04: integration d63d8ef60 failed `cargo build -p fin` on Windows (fin-sandbox `check_files`, #874's d3dd2cef8, used a Unix-only API). It is now `cfg(unix)`.
- Lane-wide: finish #942 through its child, and deliver #823 row 6's Windows exports to lane e.

## Status
- This branch: the real Windows `cargo build --release -p fin` at 0608dfe04 passed (cw2 log). `land submit` runs from t3code's worktree `p3b-8j-t14-plan-content-…` (switched to this branch; out: `~/.local/state/land/p3b-submit-sandbox.out` there); its check waits on t3code's heavy lock.
- cw2 done: cross set on #823 (comment 22435, zip attached), e pinged. Its e2e render failed step 8 on Windows (`--overwrite` refused since #1057); fix on branch `p3b-e2e-render-win` (56acba722, worktree `../p3b-e2e-render-win`, not pushed).
- Windows run `cw3` (log `p3-scripts/cw3.log`, ends P3B-END): e2e render with that fix + `mix_digest_equal_for_pcm_sources` (`--test all`).
- #942 (branch `p3b-plugin-profiles`, home head d0c0547d8): an Opus child is writing review round 4b's R1–R6.
  - Child thread `mcp:launch:0a2896c868b59a3f421ed73efa10036433871f80bf74235008f4d4deb1ad17a1`, env `287b8a1e-5675-47d5-8ba6-05773f797ce6`.
  - Its check job r5 is running: fmt, host and Windows clippy, red/green vitest. It then commits, pushes and reports the head SHA with the red/green results.
- #823 belongs to lane e. e is regenerating the Mac cross set at d63d8ef60 and will post a zip on #823 and ping p3b.

## Next step
1. Submit running (see Status): then `land wait --remote home`; afterwards `wt-done` that t3code worktree and this one.
2. When cw3 ends: post the PCM/FLAC mixDigest on #823; if e2e render passed, push `p3b-e2e-render-win`, gates, `land submit --lane p3b`.
3. When e's Mac zip arrives, on Windows run `reference_render <aside-name> --export <file>` for each Mac file (Media Foundation decodes the H.264 ones). Post T5 min/p5/median and the count below T5 on #823.
4. #942, once the child reports:
   - Review the R1–R6 diff: read it yourself, or send a fresh Codex high review with the round-4b findings.
   - Then full gates, `land submit --lane p3b --task 942`, `land wait`.
   - Then remove the child's worktree and its target dir `~/.cache/fin-targets/p3b-profiles` on pc-worker (15 GB; orch 22412: pc-worker disk).
5. Next tasks, from `tasks next --lane p3b`:
   - #942 (held).
   - #189: a stale claim by lane a; ask orch before using `--steal`.
   - #812: needs a Linux desktop host.

## Blockers / questions
- None on the owner.
- #922 stays released, blocked on #917/#964.

## Last verification
- 0608dfe04:
  - `cargo clippy -p fin-sandbox --all-targets -D warnings` on Linux and on `--target x86_64-pc-windows-gnu`: clean.
  - `cargo test -p fin-sandbox --lib resolve`: 2 passed.
- The real Windows build at 0608dfe04 is still pending (run `cw2`).
