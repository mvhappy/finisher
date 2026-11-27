# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).

Status:
- Measurement script: scripts/dev/measure-agent-test-time.mjs (committed).
- Found: sccache ~0% Rust hits across target dirs (build-script crates key on OUT_DIR); SCCACHE_BASEDIRS no help.
- Found: every vitest run rebuilds the release test-hooks addon + 4 cargo builds (globalSetup).
- Found: crates/fin has ~64 integration test binaries (64 links, run serially by cargo test).
- nextest -p fin 78-106 s vs cargo test 139-169 s. Gates cold 573 s, warm 74 s.
- Incremental (no sccache): fin edit 23->9 s, fin-core edit 64-82->22-35 s, +4.5 GB.

Tasks (plan docs/superpowers/plans/2026-11-27-test-speed.md): #851-#858. Held: #851 nextest, #854 typecheck,
  #857 incremental. Lane a holds #856 (macOS RAM disk).
Next step: C-only sccache cold build vs rustc wrapper (running); then owner proposal (incremental +
  sccache C-only + per-lane dir); nextest config + per-crate parity; typecheck stall under load.
- tsc 7 on apps/finisherd stalled 37 min at load 31 (gate was 23 s at low load): profile threads/memory.

Blockers/questions: orch asked for fleet numbers.
- Split with L4 agreed: L4 owns land-check.sh, land-plan.mjs, check-golden-schema.mjs. Tell L4 before
  changing vitest globalSetups, fresh-bins.ts, fin-node/test/build.ts, Cargo profiles, gates.mjs.
- L4 data (worker2): addon built 3x in release per vitest setup (8 min after a core change); -p subsets
  cause feature churn (7 min); fin-core change = ~790 release test binaries, 25 min on 6 cores.
- L4 land-check: persistent warm target dir, builds default members once, tries release incremental itself.
  Send L4 the flag/config if nextest or a linker lands.

Fleet 24 h (test/build h of active h; top): pc-worker-ubuntu 25.5/72 gates, addon, test -p fin;
  worker1 11.2/29.7 addon (avg 20 min), gates; olhapi-t3code 14/35 typecheck (avg 5), gates, addon;
  worker2 3.9/22 clippy, gates (land-check subagent runs undercounted); Mac 20.6/51 fin-store 10.9 h
  (271 runs; no tmpfs runner on macOS), gates, addon.
- Measured here: cold `cargo test -p fin --no-run` 107 s; test run ~15 s without server tests;
  cold production addon build 350 s (3 cargo release invocations: fin-node, fin-workers, fin-sandbox).

Last verification: measure script run on pc-worker-ubuntu 24 h window.
