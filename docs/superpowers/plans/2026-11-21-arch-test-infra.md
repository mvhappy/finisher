# Architecture decisions, stream H: test infrastructure and flakes — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests (for a flake, a reproduction of its cause), run them and see them fail for the stated reason, then implement.**

**Scope.** Stale goldens, stale binaries and load flakes in the test suites, one Gitea issue per task, each on its own branch from the integration branch, landed before the next starts. A flake counts as fixed only once it has a cause: reproduce it under load (a parallel `stress` or a second test run) before the fix, loop the file under load after it. Without a reproduction in about 60 loaded runs, the issue gets a comment naming what the next sighting should capture and stays open.

| Task | Issue | Area | Branch | Kind |
|---|---|---|---|---|
| 1 | #409 | fin-wasm fonts golden | `arch-409-fonts-golden` | golden |
| 2 | #400 | test binaries in `$CARGO_TARGET_DIR` | `arch-400-*` | code |
| 3 | #406 | agent-codex-probe launch cwd | `arch-406-*` | flake |
| 4 | #401 | projects.test moved project | `arch-401-*` | flake |
| 5 | #407 | control.test store budget | `arch-407-*` | flake |
| 6 | #411 | console-plugin non-TTY timeout | `arch-411-*` | flake |
| 7 | #389 | agent-attribution argsHash | `arch-389-*` | flake (maybe #400) |
| 8 | #381 | fin-workers EAGAIN spawn | `arch-381-*` | flake |

Not in this stream: #405, #394 and the second half of #380 (they wait for the owner's `u2-s1` branch).

**Global constraints.** `AGENTS.md`; parked branches are not touched (only the smallest additive edit in a file on their list, named in the handoff). Timing bounds follow the repo's convention: asserted only under `FIN_STRICT_TIMING=1` (#410).

---

## Task 1: the fin-wasm fonts golden after FIN_TEXT_REVISION 4 (#409)

**Problem.** `crates/fin-wasm/tests/fonts.rs` `measure_with_fetched_fonts_equals_native` fails on the integration branch: `tests/golden/fonts.json is stale`. The issue guessed the fetched font bytes changed. They did not: the regenerated golden differs only in `frames` (all eight plan hashes); `fonts` and `project` are byte-identical.

**Cause (verified).** `25259290a` (#225, "stop laying out caption lines after maxLines + 1") bumped `fin_text::FIN_TEXT_REVISION` from 3 to 4. A measured plan names its engine (`Plan.text_engine`, `fin_text::Measurer::fingerprint()`, which contains `rev/<FIN_TEXT_REVISION>`), so every measured frame's hash moves with the revision. #225 and the golden's last bless (`71c99b113`, schema 8) were on separate branches; neither saw the other. With the constant set back to 3 locally, the committed golden passes unchanged: the caption layouts of `17-captions` are the same (no caption there exceeds its `maxLines`), so the change is the engine name alone, not a regression.

**Files.** `crates/fin-wasm/tests/golden/fonts.json` (re-blessed); `crates/fin-wasm/tests/fonts.rs` (stale message, if decided); `crates/fin-wasm/tests/node/t0.mjs` reads the golden (no change).

**Open design points** (recommendation first):

1. **Re-bless or treat as regression.** (a) *Recommended:* re-bless; the only change is the intended revision in the engine fingerprint. (b) Hold: nothing in the evidence points to a layout change.
2. **Say why a golden is stale.** (a) *Recommended:* the stale assertion names which top-level keys differ (`frames` only, `fonts`, `project`) and, when only `frames` do, the current engine fingerprint, so the next revision bump reads as one at a glance. (b) Leave the message as it is.

- Decided (design review, 2026-11-21): 1 (a): the rev-3 experiment reproduces all eight committed hashes with today's layout code, so the fingerprint string is the only change. 2 (a) with an addition: the golden records the engine it was blessed under (top-level `textEngine`, a measured frame's `text_engine`), and the stale message names the differing keys and says either "the engine changed (was A, now B): expected after a revision or shaping-dependency bump" or "the engine is unchanged, so the plans changed: find the cause". Printing only today's fingerprint would read the same for a bump and for a real plan change. `t0.mjs` ignores the extra key. After blessing, the golden diff must be the eight `frames[].blake3` plus `textEngine`, `fonts` and `project` byte-identical; the Node run uses a wasm build made at rev 4. No escalation: test and golden only.

- [x] **Step 1.** The failing test exists (the stale golden on the integration head).
- [x] **Step 2.** (if 2a) the message change; `FIN_WASM_FONTS_BLESS=1 cargo test -p fin-wasm --test fonts`; the test and the Node run (`tests/node/t0.mjs` under `pnpm test`) pass.
- [x] **Step 3.** Full set, review, land; the commit says why the bless is right. Full set: `cargo test --workspace` and `pnpm test` pass apart from #397 (asset-url FileHandle) and two setup misses in a fresh worktree (no production fin-node build: the `fin` server tests and `agent-claude-shell` pass once it is built); `node scripts/gates.mjs` 50/50. Codex review: no blockers, both message suggestions taken.

---

## Task 2: tests never run a stale cargo-built binary (#400)

**Problem.** The vitest global setup (`packages/fin-node/test/build.ts`) brings `fin` up to date only in `<repo>/target/{debug,release}`. The tests resolve binaries through `cargoProfileDirs` (`apps/finisherd/src/cargo-target.ts`): `$CARGO_TARGET_DIR/release`, then `$CARGO_TARGET_DIR/debug`, then the checkout's `target/`. A release binary that an earlier `pnpm e2e` left in `$CARGO_TARGET_DIR` therefore wins and is never rebuilt. Seen twice, both deterministic after a merge: `agent-attribution` `argshash_matches_fin_own` (a stale `fin`) and all 18 tests of `agent-claude-auto` (a stale `fake-claude`).

**Which binaries.** Every binary a test resolves through `cargoProfileDirs`:
- `fin`: `debugBin("fin")` (7 sites) and `resolveFinPath` (`agent/settings.ts`). Its bundled candidate (`dirname(workersBinaryPath())`, the test build's `test/native/`) holds no `fin`.
- `fake-claude`, `fake-codex` (`fin-agent-fakes`): `debugBin` (14 sites).
- `fin-workers` and `fin-sandbox-exec` are safe: `copy-workers.mjs --test` rebuilds them (release, honouring `CARGO_TARGET_DIR`) into `test/native/` on every run, and that copy resolves first.

**Files.** New `apps/finisherd/test/support/fresh-bins.ts` (the binary list and the global setup); `packages/fin-node/test/build.ts` (drops its `fin` loop); `vitest.config.ts` (`globalSetup` after the fin-node build); `apps/finisherd/test/agent-claude-isolation.test.ts` (its own lookup becomes `debugBin`); `apps/finisherd/test/support/debug-bin.ts` (comment); new test `apps/finisherd/test/fresh-bins.test.ts`.

**Open design points** (recommendation first):

1. **How a stale binary is avoided.** (a) *Recommended:* the setup brings every listed binary up to date in every profile dir that `cargoProfileDirs` lists and that already holds it (`cargo build -p <pkgs> [--release]` with `CARGO_TARGET_DIR` set to that dir's root). This is the issue's own suggestion and keeps "none is built anew", so a single-file run stays cheap when nothing changed. (b) Build `fin` and the fakes fresh into `test/native/` on every run and resolve them there first: one known-fresh copy, but a release `fin` build on every vitest run, even when none was built before. (c) Pick the newest by mtime: a newer file is still not necessarily this tree's.
2. **Keeping the list complete.** (a) *Recommended:* one exported list (`FRESH_BINS`: binary → package) that the setup uses, plus a test that scans `apps/**/test/**/*.ts` for `debugBin("<name>")` and fails when a name is missing from it (`fin` from `resolveFinPath` listed explicitly). (b) A comment only.
3. **CI.** Keep today's rule: under `CI` the setup does nothing (CI builds the binaries itself, with the workspace's features, right before the run).

- Decided (design review, 2026-11-21): 1 (a), refined: the plan follows the resolver. For each listed binary the setup rebuilds only the copy the tests would run (the first existing path in `cargoProfileDirs` order, i.e. what `debugBin`/`findBinary` returns); copies further down are never run. One cargo call per package with e2e's arguments: `cargo build [--release] -p fin`, `-p fin-eval`, and `-p fin-agent-fakes --bin <name>` per existing fake (a combined `-p` selection unifies features and would alternate with e2e's builds; a plain `-p fin-agent-fakes` would build a fake that did not exist). Keep `build.ts`'s 600 s timeout, `stdio: inherit`, a failing cargo failing the run; the setup runs after `build.ts` (shared cargo lock). 2 (a), widened: the list is `fin`, `fin-eval`, `fake-claude`, `fake-codex` (`fin-eval` and `fin` are resolved by `packages/eval/src/attempts.ts` `findBinary` for the eval tests). The scan covers `debugBin("…")` in `apps/**/test`, `findBinary("…")` in `packages/eval/src`, and fails on a direct `cargoProfileDirs` use in tests outside `debug-bin.ts` (`agent-claude-isolation.test.ts:35` moves to `debugBin`). 3: no-op under `CI`, as today. Comments in `build.ts` and `debug-bin.ts` corrected. No escalation: test support only; `src` resolvers unchanged.

- [ ] **Step 1 (failing test).** A pure planner `freshBuilds(repo, env, exists)` → `[{ targetDir, profile, packages }]`: a release `fake-claude` and a release `fin` under `CARGO_TARGET_DIR` (relative and absolute) plan a release build there with both packages; a debug `fin` under the checkout's `target/` plans that one; a root that holds nothing plans nothing; a dir listed twice is built once. The completeness scan fails before the list exists.
- [ ] **Step 2.** Implement; move the `fin` loop out of `build.ts`; `vitest.config.ts` adds the setup. Reproduce: leave an old release `fake-claude` in `$CARGO_TARGET_DIR` (an older commit's build), run `agent-claude-auto.test.ts` before and after.
- [x] **Step 3.** Full set, review, land. Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files, apart from #397's FileHandle errors (asset-url); `node scripts/gates.mjs` 50/50.
  - Review (Codex, 2026-11-21): no blockers. Taken: `cli-homes.ts` is the first global setup, so its cleanup holds when a build after it fails; the scan covers every package's tests and says it is a guard for literal-name calls. Not taken: a typed caller list (the scan is enough for today's two lookups); a `fin` staged by hand in `test/native/` (no build puts one there). Out of scope, pre-existing: `plugins-sdk-e2e.test.ts` copies `<repo>/target/debug/rust-tools` after its own `cargo build`, wrong under a `[build] target-dir` config.

- [x] **Step 1 (failing test).** `apps/finisherd/test/fresh-bins.test.ts`: `freshBuilds(repo, env)` → `[{ targetDir, args }]`: nothing built plans nothing; a release `fin` and `fake-claude` under `CARGO_TARGET_DIR` (absolute and relative) plan `build --release -p fin` and `build --release -p fin-agent-fakes --bin fake-claude` there, not the checkout's losing debug copies; release over debug in one root, `fin-eval` and a lone `fake-codex` by their own calls; a `CARGO_TARGET_DIR` without the binary rebuilds the checkout's copy; `CARGO_TARGET_DIR=target` plans each once. The completeness scan (`debugBin`/`findBinary` names in `FRESH_BINS`, no direct `cargoProfileDirs` in tests). Failed before the module existed.
- [x] **Step 2.** Implemented. Reproduced (2026-11-21): a release `fake-claude` built from a source whose `--version` exits 3, the source then restored: without the setup all 23 `agent-claude-auto` tests fail; with it cargo rebuilds the fake and all 23 pass.
- [ ] **Step 3.** Full set, review, land.

---

## Task 3: the Codex probe's host-cwd test needs no fake (#406)

**Problem.** `apps/finisherd/test/agent-codex-probe.test.ts` `host_launch_cwd_must_be_the_hosts_own_workspace` failed on a loaded host in a full `pnpm test` and again with its file alone; a later rerun hung past 30 minutes.

**Cause (verified).** It is the one test in the file that calls `install()` (a copy of `fake-codex`) under a plain `test`, not `withFake`, so it fails with `ENOENT … copyfile '<repo>/target/debug/fake-codex'` wherever `fake-codex` is not built (a fresh landing worktree whose `cargo test --workspace` has not run, as on the media-only d6-small landing): deterministic, alone or in the full run, load-independent. Reproduced by hiding the worktree's `fake-codex`: the test fails with that `ENOENT`, every `withFake` test skips. With the fake present it passes, also looped under load (below). The test needs no binary at all: `probeLaunch` → `codexLaunch` only puts the path in `argv[0]` (`agent/codex/launch.ts:414`). The 30-minute hang is not this test (it reaches no process); unverified, it fits a vitest global setup waiting on a busy cargo lock: `fresh-bins.ts` bounds each build at 10 minutes (#400), fin-node's `build:test` setup has no bound of its own.

**Files.** `apps/finisherd/test/agent-codex-probe.test.ts`.

**Open design points** (recommendation first):

1. **The fix.** (a) *Recommended:* pass a path in the test's temp dir (`join(tmp, "codex")`) instead of `install()`: the test checks launch planning only and keeps running without the fake. (b) Guard it with `withFake`: it would then skip where the fake is missing, hiding a check that needs nothing.

- Decided (design review, 2026-11-21): (a). (b) would not even fix it under `FIN_REQUIRE_SERVER=1` (CI), where `withFake` does not skip. `codexLaunch` reads only the vendored `pin.json` and `features.txt`; `openHostSandbox` makes directories and the environment and spawns nothing here. The mirror case `flags_hash_covers_flags_not_session` (`withFake`, but only `probeLaunch`/`flagsHashOf`) becomes a plain test the same way. No other test in the file or in `agent-codex-detect`/`agent-cli-shared` uses the fake unguarded. No escalation.

- [x] **Step 1 (reproduction).** With `fake-codex` hidden the test fails (`ENOENT … copyfile …/target/debug/fake-codex`), the `withFake` tests skip; with it present, 30/30 loaded runs (8 CPU burners, load ~10) pass.
- [x] **Step 2.** (a) for both tests. With the fake hidden: 7 pass, none fails; with it hidden and `FIN_REQUIRE_SERVER=1` both pass; with it present the file passes (31).
- [ ] **Step 3.** Full set, review, land.
