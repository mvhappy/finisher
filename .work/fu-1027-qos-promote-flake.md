# fu-1027-qos-promote-flake

Goal: #1027 — qos-promote tests hold `test.qos`/`test.helper` on a test-controlled gate (`releaseFile`), no run time as a window.

Status: cccf427c9 reviewed LAND (Codex, grade A). Verified on worker2 before the latest integration.
- Unverified: merge with current home/sp4c-edit-breadth (worker2 builds stopped by owner order). Conflicts:
  test_kinds.rs: keep integration's `wait_ms: Option<u64>` (120 s default doc) and add `release_file`;
  test_family/kinds.rs qos(): `until = now + wait_ms.unwrap_or(120_000)`, keep the `!released(ctx, gate)`
  loop condition; generated schema/index: `pnpm regen --merge`.

Next step: on another machine: merge home/sp4c-edit-breadth as above, then qos-promote file (and 3x FIN_STRICT_TIMING=1), finisherd typecheck, `pnpm gates`; push; lane C lands; close #1027.

Blockers/questions: none.

Last verification (review fixes): cargo test -p fin-workers 650 passed; repro old 0/3 pass, new 3/3 (9/9); FIN_STRICT_TIMING=1 file 10/10; typecheck ok; check-test-waits ok; gates 63/63.
