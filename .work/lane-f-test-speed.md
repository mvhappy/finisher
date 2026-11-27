# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).

Status:
- Measurement script: scripts/dev/measure-agent-test-time.mjs (committed).
- Found: sccache ~0% Rust hits across target dirs (build-script crates key on OUT_DIR); SCCACHE_BASEDIRS no help.
- Found: every vitest run rebuilds the release test-hooks addon + 4 cargo builds (globalSetup).
- Found: crates/fin has ~64 integration test binaries (64 links, run serially by cargo test).
- Cold `cargo test -p fin --no-run --timings` running (target ~/.cache/fin-targets/lanef).

Next step: read timings; time gates per step; write plan docs/superpowers/plans/2026-11-27-test-speed.md.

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
