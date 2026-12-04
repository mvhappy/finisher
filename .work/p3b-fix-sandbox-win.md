# p3b-fix-sandbox-win (lane p3b handoff, 2026-12-04)

## Goal
- Land the Windows e2e render fix (260675dc8: steps 8-10 export under a new `--out`, since #1057 refuses `--overwrite` on Windows). The fin-sandbox Windows build break is fixed in integration by fu-831 (d42b4cc10, `cfg(target_os = "macos")`), which superseded 0608dfe04 in merge 912d7f385.
- Lane-wide: finish #942 through its child, and deliver #823 row 6's Windows exports to lane e.

## Status
- This branch: only the e2e render fix differs from integration. Land history: rejected once by an unrelated vitest teardown race (#1112), once by a conflict with fu-831; resubmitting after merging integration.
- cw2 done: cross set on #823 (comment 22435, zip attached), e pinged. Its e2e render failed step 8 on Windows (`--overwrite` refused since #1057): fixed in this branch (260675dc8, cherry-picked from `p3b-e2e-render-win`, which goes away after the land).
- cw3 at 0608dfe04 + the e2e fix: `pnpm e2e render` PASS on Windows; PCM/FLAC mixDigest on Windows = Linux's pinned f4636d18… (to post on #823).
- #942 (branch `p3b-plugin-profiles`, head 22b2ae299: R1–R6 done; my round-5 review on #942 comment 22470 found B1–B3).
  - Fixer (full-access Opus, pc-worker): thread `mcp:launch:cebb4fdd77c229b0b6f5c30407cf83bd0cb1c201b59789ac6e3e59c7b3356321`, env `287b8a1e-5675-47d5-8ba6-05773f797ce6`, task `node:delegated-task:command%3Amcp%3Ab735e799-c3c2-4a4e-abd4-2f314dc4e335%3Aremote-delegate%3A8bd1b98f-2cc1-4730-accb-5ba0fbda6c9e`. It pushes per blocker, runs full gates, removes its target dir, reports.
- #823 belongs to lane e. e is regenerating the Mac cross set at d63d8ef60 and will post a zip on #823 and ping p3b.

## Next step
1. Submit running (see Status): then `land wait --remote home`; afterwards `wt-done` that t3code worktree and this one.
2. After the land: `wt-done` ../p3b-e2e-render-win and delete its remote branch.
3. When e's Mac zip arrives, on Windows run `reference_render <aside-name> --export <file>` for each Mac file (Media Foundation decodes the H.264 ones). Post T5 min/p5/median and the count below T5 on #823.
4. #942, once the child reports:
   - Review the R1–R6 diff: read it yourself, or send a fresh Codex high review with the round-4b findings.
   - Then full gates, `land submit --lane p3b --task 942`, `land wait`.
   - The fixer removes `~/.cache/fin-targets/p3b-profiles` (orch 22412: pc-worker disk); after the land remove its worktree.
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
