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

- [x] **Step 1 (failing test).** `apps/finisherd/test/fresh-bins.test.ts`: `freshBuilds(repo, env)` → `[{ targetDir, args }]`: nothing built plans nothing; a release `fin` and `fake-claude` under `CARGO_TARGET_DIR` (absolute and relative) plan `build --release -p fin` and `build --release -p fin-agent-fakes --bin fake-claude` there, not the checkout's losing debug copies; release over debug in one root, `fin-eval` and a lone `fake-codex` by their own calls; a `CARGO_TARGET_DIR` without the binary rebuilds the checkout's copy; `CARGO_TARGET_DIR=target` plans each once. The completeness scan (`debugBin`/`findBinary` names in `FRESH_BINS`, no direct `cargoProfileDirs` in tests). Failed before the module existed.
- [x] **Step 2.** Implemented. Reproduced (2026-11-21): a release `fake-claude` built from a source whose `--version` exits 3, the source then restored: without the setup all 23 `agent-claude-auto` tests fail; with it cargo rebuilds the fake and all 23 pass.
- [x] **Step 3.** Full set, review, land. Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files, apart from #397's FileHandle errors (asset-url); `node scripts/gates.mjs` 50/50.
  - Review (Codex, 2026-11-21): no blockers. Taken: `cli-homes.ts` is the first global setup, so its cleanup holds when a build after it fails; the scan covers every package's tests and says it is a guard for literal-name calls. Not taken: a typed caller list (the scan is enough for today's two lookups); a `fin` staged by hand in `test/native/` (no build puts one there). Out of scope, pre-existing: `plugins-sdk-e2e.test.ts` copies `<repo>/target/debug/rust-tools` after its own `cargo build`, wrong under a `[build] target-dir` config.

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
- [x] **Step 3.** Full set, review, land. Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files apart from #397 (asset-url); gates 50/50.
  - Review (Codex, 2026-11-21): no blockers; both tests keep their assertions (`flagsHashOf` leaves out `argv[0]`; the cwd cases are refused before argv is built). The hang note above is marked unverified.

---

## Task 4 (not reproduced): projects.test moved-project flake (#401)

Not reproduced in 120 loaded runs (60 alone under 8 CPU burners; 60 as four concurrent copies plus 4 burners; the 2 failures of the latter were the harness's own: concurrent vitest runs in one checkout rebuild `packages/fin-node/test/native`). Neither sighting recorded the error, so the issue stays open with a comment naming what the next sighting should capture (the error and stack, the duration against the 30 s timeout, the load, a merge just before).

---

## Task 5: `auth.audit.list {since}` scans the whole log when few rows are newer (#407)

**Problem.** `apps/finisherd/test/control.test.ts` `control_store_budget` failed in a loaded full run on `listSince` (p99 ~125-150 ms).

**Cause (verified; a real defect, not a loose bound).** `Audit.list` (`apps/finisherd/src/control/audit.ts:190`) runs `… WHERE at >= ? ORDER BY id DESC LIMIT ?`; SQLite plans it as `SCAN audit` (the rowid backwards, filtering `at`), not the `audit_at` index. When fewer than `limit + 1` rows are newer than `since`, it reads every row: 4.5 ms at 100k rows on an idle 6-core host, against the spec's budget of p99 ≤ 1 ms per statement (5A spec §3.1, "Event loop"), and ~115 ms median at load 11. The budget test hits that case only when it runs slowly: it asks `since: Date.now() - 1000`, and its 2000 `append` rows (`at` = the time after the fill) are newer than that only when the steps before take under a second; the `auth.fail` rows aggregate per minute (~20 rows). Idle, 50+ rows match and the scan stops early (0.18 ms); under load, ~20 match and it scans all 100k. Reproduced: 11 of 30 runs at load ~11 failed the median bound (≤ 25 ms) with `listSince` medians of 92-122 ms, every other statement ≤ 0.25 ms. `at` is the clock's value at the write (`Audit.append`), so it is not guaranteed to rise with `id`.

**Files.** `apps/finisherd/src/control/audit.ts` (`list`); `apps/finisherd/scripts/control-budget.ts` (the `since` case made deterministic); `apps/finisherd/test/control.test.ts`; 5A spec §3.1 design note.

**Open design points** (recommendation first):

1. **The query.** (a) *Recommended:* exact and bounded either way: when `since` is given, probe the `audit_at` index for at most `K` matching ids (`SELECT id FROM audit INDEXED BY audit_at WHERE at >= ? [AND the other filters] LIMIT K`, `K` a few pages, e.g. `4 × (limit + 1)`); fewer than `K` matched: fetch those rows by id, newest id first (a sort of < `K` rows); otherwise the rowid scan as today (many rows match, so the newest ids hit them at once whenever `at` roughly follows `id`). Same rows, same order, same cursor. (b) Make `at` non-decreasing at the write (`max(clock, last at)`) and walk the `at` index (`ORDER BY at DESC, id DESC`): O(limit) always, but it changes what `at` records after a clock step back, and existing logs are not monotone. (c) Only loosen the test: leaves the statement over the spec's budget even idle.
2. **The test.** (a) *Recommended:* the budget measures `listSince` in its worst case on purpose (a `since` with fewer than one page newer, and one with many), and a deterministic check that the few-rows case reads the index, not the table: `EXPLAIN QUERY PLAN` of the statement `Audit.list` prepares (an exported SQL builder or a test hook) names `audit_at`. The timing bounds stay as they are (`FIN_STRICT_TIMING=1` for the strict ones). (b) Timing only.

- Decided (design review, 2026-11-21): 1: neither (a) nor (b). The same defect has two more cases: the last page of a `since` listing (`id < cursor` reads everything older) and `since` with a `kind` few rows have (`audit_kind` walked, `at` filtered); (a)'s "rowid scan as today" keeps them, and its probe with a `kind` is unbounded. Instead the page statement keeps today's form plus `id >= ?lo`, in two tiers, only with `since`: (1) `lo = hi − 4 × (limit + 1)` (`hi` the cursor or `MAX(id) + 1`); a full page is the answer (every match outside has a smaller id); (2) else `lo = MIN(id) FROM audit INDEXED BY audit_at WHERE at >= ?` (covering), and the page again when it is below the window. Exact (cursor and kind stay in the statement; one synchronous call on the only writer); bounded by the window or by the rows newer than `since`. Residual in the spec note: ~2.7 ms when all 100k rows are newer and the window held no full page. (b) would change what `at` records (escalation); (c) leaves the statement over budget. 2: (a), widened: the budget takes `since` and the cursor from the table (four keys: `listSinceFew` 10 newer rows, `listSinceMany` all, `listSinceLastPage` 10k newer with a cursor 20 rows above their oldest, `listSinceKind` a kind none of the few has); the plan check covers the page statement for each cursor × kind shape (a rowid range or `audit_kind (kind=? AND id>?)`, never a bare `SCAN audit`) and the `MIN(id)` statement (`COVERING INDEX audit_at`) through an exported builder (`auditPageSql`, `AUDIT_MIN_ID_SQL`) that `Audit.list` prepares; an exactness test pages `list` against a plain filter over since × kind × limit with a non-monotone `at` and id gaps. No escalation.

- [x] **Step 1 (failing test).** The plan check (no builder: fails); the budget's worst cases idle: `listSinceFew` 5.9 ms, `listSinceLastPage` 5.5 ms, `listSinceKind` 10.1 ms medians, over the strict 1 ms.
- [x] **Step 2.** Implemented (`audit.ts` 356 lines). Idle medians now 0.09 / 0.20 / 0.40 / 0.05 ms (p99 ≤ 0.45); `FIN_STRICT_TIMING=1` budget, plan and exactness tests pass; the 23 test files that list the audit log pass (379).
- [x] **Step 3.** Spec note (5A §3.1), loaded loop, full set, review, land. Loaded loop (10 burners, load ~13): 30/30 (11/30 failed before). Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files apart from #397 (asset-url); gates 50/50. Landed from `arch-407-audit-since`, a copy of the branch without a commit that had taken in napi-rs temporary files.
  - Review (Codex, 2026-11-21): blocker: after a clock step back the few rows newer than `since` can sit at both ends of the log (ids 1-3 and the newest), so `MIN(id)` is 1 and the page walks the whole log (7-27 ms). Fixed within the decided design (bounded by the `at` matches when few): tier 2 first counts the rows at or after `since` up to `W` on the covering index (`AUDIT_COUNT_SINCE_SQL`); fewer than `W`: the page takes exactly those ids (`id IN` the index's); else the `MIN(id)` bound. The budget's `listSinceRollback` (ids 1-3 newest by time) took 49 ms with the first fix, 0.12 ms now; the exactness test has rows newest by time at both ends and checks each page's `next`; `measureControlBudget` refuses fewer than 20k rows. Not taken: `since: 0` with a kind none has (3.6 ms, stated as a residual).
  - Re-review (Codex, 2026-11-21): blocker: at exactly `W` rows newer than `since` (8 with `limit: 1`) spread to both ends after a clock step back, the `MIN(id)` bound still ranged over the log (8 ms). Fixed: the count bound is `max(W, AUDIT_FEW_ROWS = 1024)`, so up to 1023 such rows take the `id IN` page (0.1-0.4 ms at 8-1023 rows, load ~17; 7 ms from 1024, the stated residual). Taken: the `few` plan check asserts the outer point lookup (`rowid=?`, `kind=? AND id=?`); `listSinceRollback` also gives the newest row a new time.
  - Re-review 2 (Codex, 2026-11-21): blockers, both in a monotone log: a low cursor or a kind with ~40 rows under a broad `since` fell to the `MIN(id)` walk of the whole `at` index (3.6 ms; the old walk read ~50 rows), and at `limit: 1000` the `id IN` page took up to 4003 lookups (1.3 ms). Restructured: after the window, the first bounded path: the plain walk when fewer than `AUDIT_FEW_ROWS` rows (of the kind) are under the cursor (`auditCountBelowSql`, the rowid or `audit_kind`), the `id IN` page when fewer than that are after `since`, else the `MIN(id)` bound; the probes and the `id IN` page stop at 1024 rows whatever the limit. Those cases now 0.1-0.3 ms; the budget adds `listSinceRareKind` and `listSinceOldestPage`, and `listSinceRollback` has 300 rows at both ends (over a window, under 1024), so a cap back at `W` would show.
  - Re-review 3 (Codex, 2026-11-21): no blockers; every path bounded as claimed (the window ≤ `W` ids, probes and the walk and `id IN` page < 1024 rows), the `MIN(id)` path the only one growing with the log. Taken: the spec's residual says the two counts are independent. Not taken: a branch-selection assertion at `limit: 1000` (it needs a hook into a private choice; the budget's rollback case times the transition).

---

## Task 6: console-plugin non-TTY test times out under load (#411)

**Diagnosis (2026-11-21, paused before design review).** `apps/finisherd/test/console-plugin.test.ts` `non_tty_mutations_are_console_needs_tty_and_reads_run_anywhere` starts a server and then spawns 14 console children one after another (`node src/main.ts <command>`: 8 mutating commands that must refuse without a terminal, 6 reads). Timed per step: idle (load ~3) 17.6 s, the server start 1.3 s and ~1.15 s per child; under 10 un-niced CPU burners (the test at nice 10, load ~11) 20 of 20 runs time out: the server start waits first (18-24 s), then 10-22 s per child. Each child imports the whole server through `src/main.ts`, so the cost is 14 child starts in series.

**What the children add.** Every mutating command reaches `confirm.ts` (`if (!prompt.isInteractive()) throw needsTty(command)`), and the real terminal test is one predicate, the default prompt's `stdin.isTTY && stdout.isTTY` (`console/prompt.ts:32`). The in-process runs (`NOT_A_TERMINAL`) already check each command's gate; a child adds the default prompt's detection, `main.ts`'s dispatch, the exit code and the stderr line, the same for every command. Measured: importing `src/main.ts` 1.08 s, `src/console/main.ts` alone 0.63 s.

**Files.** `apps/finisherd/test/console-plugin.test.ts`; (if 1b) `apps/finisherd/src/main.ts`.

**Open design points** (recommendation first):

1. **The test.** (a) *Recommended:* one child for a mutating command and one for a read (real stdin and stdout pipes, `main.ts`'s exit code and stderr), every command of both lists in process as now: 2 children instead of 14 (~2.5 s idle against 17.6 s), the same claims. (b) Keep 14 children, spawn them in parallel: on a saturated host the starts still compete for the CPU. (c) A larger timeout: hides the cost rather than removing it.
2. **The console start.** (a) *Recommended:* not in this issue: loading the server modules lazily for console commands (`main.ts` imports `console/main.ts` first and the server only for `serve`) saves ~0.45 s per console run in production, but it changes a production entry point for a test's sake; a follow-up issue. (b) Do it here.

- Decided (design review, 2026-11-21): 1 (a), amended: every mutating gate is the one `requireTty` (`plugin.ts`, `registry.ts`), and the shared process path (the default prompt, dispatch, exit code, stderr line) is also exercised by `console.test.ts` `non_tty_is_console_needs_tty` with other commands (its list has no `plugin` or `registry` command); the reads have no child-only behaviour (one `withConnection`), only that a read's process exits on its own. So: two children at once (`plugin install`, `registry status team`, a read that connects), the 90 s timeout kept (a hang guard); all eight mutations in process; all six reads in process too (only `plugin search` was), with a prompt that throws on `show` or `ask`, `code` 0 and an empty stderr. 2 (a): the lazy server import is a follow-up issue (a production entry point with ordering constraints: `threadpool.ts` first, `isEntry`, tests import `serve`/`start`). Also a follow-up: `console.test.ts`'s own spawned list (`spawnedAll`, 120 s) has the same latent cost. No escalation.

- [x] **Step 1 (reproduction).** The per-step timings above (20/20 time out under 10 burners).
- [x] **Step 2.** Implemented; the file passes (15).
  - Review (Codex, 2026-11-21): blocker: exit 7 alone would also pass a mutation whose gate was removed (it connects, the empty answer is `CONFIRMATION_REQUIRED`, also exit 7). Fixed: each in-process mutation asserts `CONSOLE_NEEDS_TTY` and no `CONFIRMATION_REQUIRED`; checked by removing `registry rm`'s `requireTty`: the test fails on `registry rm team`. Taken: `spawned` resolves on `close` (stderr drained); the plan says `console.test.ts` covers the process path with other commands.
- [x] **Step 3.** Full set, review, land. Loaded loop (10 burners, load 5-15): 20/20 (0/20 before). Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files apart from #397 (asset-url); gates 50/50. Follow-ups: #421 (lazy server import for console commands), #422 (`console.test.ts`'s own child per command).

---

## Task 7 (not reproduced): agent-attribution argsHash mismatch (#389)

Not #400 by its sighting (it passed alone; a stale `fin` fails alone too). Not reproduced: a local variant of `finsOwn` over 8 argvs, 150 rounds per copy, three copies at once plus 8 CPU burners (load ~11): 3600 `fin` calls, no mismatch, one frame per connection, the slowest 0.48 s (9 ms idle); the race the issue names needs a call past `execFile`'s 30 s timeout. A stale `fin` fits the sighting better and is gone since #400. The issue stays open with a comment naming what the next sighting should capture (both hashes and whether the captured one is another argv's, the `fin` path and its age, the call's duration, the load).

---

## Task 8: fin-workers `result_then_immediate_exit_is_success` EAGAIN (#381)

**Cause (verified).** The test spawns 1000 workers, 16 at a time, each in a group of its own (`h.group()`), and never closes a group. A worker that leads its group stays a zombie, its `jobhost-wait` thread blocked on the group's reap, until the group is closed (Decision 17: the leader holds the process-group id until the group's domain is released; `fin-jobhost` `commands.rs` `reap`, `Host::close_group`). So the test holds ~1000 zombies and ~1000 waiter threads at its end: measured 2132 tasks at peak in its cgroup (baseline 62), the test process at ~1005 threads, 956 of them `jobhost-wait`. Zombies and threads count against `RLIMIT_NPROC`, which is per user and shared by every agent on the machine (47339 at the sighting; since raised to 109640): under other streams' full sets that limit is the one `clone` hit. Reproduced: with `prlimit --nproc` 1200 tasks above the user's current count, the test fails with the sighting's own panic (`Spawn(Os { code: 11, kind: WouldBlock })`, `host_support/mod.rs:141`); every other `fin-workers` host test passes at 400 above. Production is not affected: finisherd closes its groups (`jobs/runner.ts`, `warm.ts`, `jobs/host.ts`, fin-node's jobhost bindings). No cgroup above the agent scopes has hit its `pids` limit since boot (`pids.events max 0`).

**Files.** `crates/fin-workers/tests/host_common.rs` (`result_then_immediate_exit_is_success`).

**Open design points** (recommendation first):

1. **The fix.** (a) *Recommended:* the test closes each worker's group after its exit, as finisherd does, so it holds at most one batch (16 groups) at a time. (b) The host retries a spawn on `EAGAIN` (bounded, logged), as the issue offered for a transient limit: the test's own accumulation is not transient, and production closes its groups, so a retry would hide a leak rather than tolerate a limit. (c) A smaller `runs`: keeps the leak, at a smaller size.
2. **A guard.** (a) *Recommended:* the reproduction itself as the check: after the loop, the host's process table holds no group of the test (or the test process's `jobhost-wait` threads are back near the batch size), so a test that stops closing its groups fails at any limit. (b) No guard: the next accumulation shows only as an EAGAIN under load.

- Decided (design review, 2026-11-21): 1 (a), after `GroupEmpty`: `exit` → `group_empty` → `close_group` (an `Exit` goes out before the tables update, so a close posted at once could take the kill path; waiting fixes the path, as `host_common.rs` and `host_unix.rs` do, and keeps 1000 `GroupEmpty` events out of the backlog). (b) would hide exactly this leak and change host behaviour (an owner-level choice); (c) keeps the leak. 2: neither variant (the host's tables are `pub(crate)`, a process-wide thread count is shared with the binary's other tests): per batch, every worker pid (from `hello`) is reaped (`kill(pid, 0)` fails `ESRCH`, a zombie still answers) before the next batch, through `host_support` `wait_reaped` (Unix; Windows has no zombie and still closes). No `fin-jobhost` change, no escalation.

- [x] **Step 1 (reproduction).** The `prlimit` run above (fails before the fix).
- [x] **Step 2.** Implemented. Without the `close_group` line the guard fails on the first batch (`run 16: pid … not reaped after close_group`), with no `prlimit`; with it the test passes (3.9 s, was 11.4 s), and the whole `host_common` binary passes at `RLIMIT_NPROC` 400 above the user's count (it failed at 1200 above). fmt and clippy clean.
  - Review (Codex, 2026-11-21): no blockers; the cause checked against the host (`waitid(WNOWAIT)`, the waiter blocked on the reap until `finalize`), `GroupEmpty` goes out after the tables update, macOS shares the Unix reap and its `kill(pid, 0)` answers a zombie, Windows has no deferred reap. Noted: `host_unix.rs` `eintr_is_retried` (10 groups) and `pre_exec_does_not_allocate` (5) keep their groups, harmless at that size; the Windows-only `concurrent_libuv_spawn_inherits_no_pipe` keeps up to 200 groups' Job Objects open (a follow-up issue).
- [x] **Step 3.** Full set, review, land. Full set: `cargo test --workspace` ok; `pnpm test` 388/388 files apart from #397 (asset-url); gates 50/50. Follow-up: #423 (the Windows stress test's open groups).
