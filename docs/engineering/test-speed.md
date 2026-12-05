# Test and build speed: a running record

*Started 2026-11-28; entries date from 2026-11-27. Kept by Lane F. Updated with every change. The
plan and its open tasks are in `docs/superpowers/plans/2026-11-27-test-speed.md`. Raw logs stay
in `archive/` (git-ignored); this file keeps only the numbers that last.*

## Why

Finisher is built by parallel agent "lanes" on a small fleet of machines. In one measured day, the
6-vCPU worker VM's lanes spent **11.2 of 29.7 active agent hours on tests and builds**. Across the
fleet it was between a fifth and a half of each machine's agent time. Each land-check entry took
about 90-98 min. The goal (owner-approved 2026-11-27) is to cut that time, measured, without
skipping, weakening or making flaky a single test.

## Method

- **Agent time** comes from the agents' own transcripts (`scripts/dev/measure-agent-test-time.mjs`).
  Each shell tool call is paired with its result, and each background run with its completion
  notice. Commands are grouped by kind (`cargo test -p fin`, gates, addon build, ...). These are
  wall times on loaded machines, so they show where time goes, not how fast a tool is.
- **Benchmarks** run before and after on the same machine, alternating runs (A B B A) inside one
  load window, with the load average next to each number. A run that timed out is counted apart,
  never as a time.
- **Machines** are described generically: a 12-vCPU Linux VM (resized to 14 vCPUs on
  2026-11-28), 6- and 8-vCPU Linux VMs, and an M4 laptop.
- **Licences**: every tool is MIT, Apache or BSD licensed and development-only. New packages
  wait out a 7-day supply-chain hold.
- **Shared config** (Cargo config, profiles, machine setup) changes only after the owner sees
  the numbers and the trade-off.

## Summary

| Date | Change | Before | After | Where it pays |
|---|---|---|---|---|
| 11-28 | cargo-nextest for crate test runs | `cargo test -p fin-store` 321-421 s | 102-155 s | every Rust test run |
| 11-28 | gates: read-only checks in parallel | warm 99 s | 87 s | every `pnpm gates` |
| 11-28 | test addon: workers and launcher in one cargo call | 203 s median | 175 s | edit Rust, run one vitest file |
| 11-28 | incremental test addon, one target dir per lane | `build:test` after a fin-core edit about 2 min | 22-39 s | every vitest run after a Rust edit |
| 11-28 | option A: incremental dev builds, sccache for C only | fin-core edit 62-81 s | 37-45 s | the edit-test loop |
| 11-28 | typecheck single-threaded under memory pressure | stalls of 10-64 min | not seen again yet | low-memory machines |
| 11-28 | target-dir hand-off touch | wrong results, silently | correct, 16 s rebuild | every worktree switch |
| 11-28 | land check's Rust tests on nextest | step p50 11.2 min | 5.7 min | every code entry in the queue |
| 12-02 | incremental gates: a step green at the same inputs is not run | warm 41-52 s | same state 0-1 s; one Rust file 35-39 s (52 s) | every local `pnpm gates` rerun |

The land check's own times are in the entries below: its Rust tests halved on nextest, and a
code check now spends most of its wall time waiting for a build slot (2026-12-01).

## Baseline (2026-11-27)

Agent time on tests and builds over 24 h, from Claude transcripts:

| Machine | test/build h of active h | Top three |
|---|---|---|
| 12-vCPU VM | 25.5 of 72 | gates 3.6 h, addon build 3.4 h, `cargo test -p fin` 3.1 h |
| 6-vCPU VM (a) | 11.2 of 29.7 | addon build 3.3 h (avg 20 min), gates 2.2 h, clippy 0.9 h |
| 8-vCPU VM | 14.0 of 35 | typecheck 3.9 h (avg 5 min), gates 2.0 h, addon build 1.4 h |
| 6-vCPU VM (b) | 3.9 of 22 | clippy 1.1 h, gates 1.0 h (land-check runs undercounted) |
| M4 laptop | 20.6 of 51 | `cargo test -p fin-store` 10.9 h (271 runs), gates 1.5 h, addon 1.3 h |

A land-check entry for a TypeScript-only change took 27 min and one for a fin-core change about
84 min. One full entry (`rust build` 30 min, `rust tests` 21 min, vitest 14 min, gates 12 min)
took 97m53s.

Two things were already in place and need no change: `debug = "line-tables-only"` for the dev
profile, and rust-lld as the default linker on x86_64 Linux (Rust 1.90 and later).

## Entries

### 2026-11-27: measuring agent time (#858)

**Problem.** Nobody knew where lane time went. **Change.** `scripts/dev/measure-agent-test-time.mjs`
reads Claude transcripts (and, from af1cb10bf, Codex sessions). It pairs each command with its
result and sums wall time per command kind. **Result.** The baseline above. **Trade-off.** It
cannot see runs that never return (a killed shell). Child threads under other homes are not
counted yet (plan Task 8).

### 2026-11-28: cargo-nextest as the Rust test runner (#851, 7acaa384c)

**Problem.** `cargo test` runs each test binary one after another. For `cargo test -p fin`, the
65 binaries summed to 289 s against a wall time of 291 s. **Change.** `.config/nextest.toml`
(no retries, no fail-fast, a slow-test report at 60 s, never a terminate timeout).
`cargo nextest run -p <crate>` runs beside `cargo test`. cargo-nextest (Apache-2.0/MIT) is pinned
fleet-wide through the dotfiles' mise config. **Parity.** Nine crates gave the same passes and the
same failures. Doctests, which nextest skips, run with `cargo test --doc` (fin-core has 8, 3 s).
**Numbers** (12-vCPU VM, alternating, load in brackets):

| Crate | nextest | cargo test |
|---|---|---|
| fin-store | 102 s (16.6), 155 s (17.6) | 321 s (9.6), 421 s (1.7) |
| fin-workers | 112 s (28.4), 109 s (7.4) | 198 s (21.6), 208 s (8.1) |
| fin-compositor | 89 s (15.7), 99 s (12.4) | 204 s (11.1), 197 s (9.2) |
| fin-core | 23 s (12.8), 29 s (11.5) | 51 s (14.5), 61 s (8.6) |
| fin | 78-106 s | 139-202 s |

M4 laptop, `cargo nextest run -p fin-store` (1566 passed, 4 skipped, every run): 517-570 s ->
307-318 s on the internal disk.

**Trade-off.** Each test runs in its own process. That is slower for crates with thousands of
tiny tests, but none of ours lost.

**In the land check** (L4's scripts, merged d66d5343f on 2026-11-28 21:37 CET): the queue
runner's code checks with a real Rust build, from its step logs. `rust tests` p50 11.2 min (n=5,
cargo test, that afternoon) -> 5.7 min (n=34, nextest, the next three days). Only indicative: the
before side is one afternoon, and each check tests the crates its change reaches.

### 2026-11-28: gates in parallel (#853, 267e6812d, ae0cb3488)

**Problem.** `pnpm gates` ran 59 steps one after another. **Change.** `scripts/gate-runner.mjs`
runs the 31 read-only node checks in a pool (at most `os.availableParallelism()`). Cargo steps and
anything that spawns cargo run in one serial lane beside the pool, and typecheck runs alone first.
Pool membership was checked by running each check under a logging `cargo` shim and an mtime scan.
Output stays grouped per step, in list order. From ae0cb3488 the running step streams live.
**Numbers** (12-vCPU VM, all 59 steps passing): warm 99.1 s and 99.7 s -> 87.7 s and 86.9 s; cold
target with sccache warm 288.9 s -> 277.9 s. **Trade-off.** The gain is small (about 12 %). Most of
the time is the serial cargo lane, which this cannot parallelise because cargo locks the target
dir.

### 2026-11-28: the test addon's binaries in one cargo call (#852, 5f825c144)

**Problem.** `build:test` built fin-workers and the sandbox launcher in two cargo calls. A few
third-party crates resolved with different features, so cargo rebuilt fin-core's chain twice.
**Change.** One call with `--features test-hooks`. **Numbers** (12-vCPU VM, edit fin-core, then
`vitest run packages/fin-node/test/hash.test.ts`, alternated): median 203 s -> 175 s. The workers
and launcher went from 71-82 s to 44-50 s. **Tried and dropped.** All three binaries in one call
(107 s), because it linked a font fetcher into the test workers. Building the workers for napi's
target, which shared nothing. Skipping binaries a run does not load, because the setup cannot tell
which ones a file spawns.

### 2026-11-28: incremental test addon, one target dir per lane (#855, 7647badb4, f9253dfee)

**Problem.** Each task's fresh worktree built cold. The test addon is a release build, so it was
never incremental. **Change.** AGENTS.md keeps one `CARGO_TARGET_DIR` per lane, handed between its
worktrees one at a time. `build:test` builds the test addon incrementally outside CI. It sets
`CARGO_BUILD_INCREMENTAL`, not `CARGO_INCREMENTAL`: build scripts inherit the latter, and sccache
then refuses their C compiles. **Numbers** (12-vCPU VM): `cargo test -p fin --no-run` 107 s cold ->
61 s in a dir another worktree had built. `build:test` after a fin-core edit went from about 2 min
to 32-39 s, then to 22 s after f9253dfee stopped clearing `RUSTC_WRAPPER`. Clearing it had made
`build:test` and plain release builds rebuild 25 C-heavy crates every time they alternated.
**Trade-off.** See the stale-target hazard below, which this introduced and which is now fixed.

### 2026-11-28: option A, incremental dev builds and sccache for C only (#857, dotfiles)

**Problem.** The machines' Cargo config set `build.incremental = false`, which overrides every
profile, to save disk. sccache wrapped rustc but missed almost every Rust compile across target
dirs (see dead ends). **Change** (owner-approved): drop the override so the dev profile builds
incrementally. sccache wraps only the host's C and C++ compilers (`CC_<host triple>`), and
`RUSTC_WRAPPER` is unset. Piloted on one VM, then rolled out to every machine. **Numbers** (12-vCPU
VM, `cargo test -p fin --no-run`, alternating, load 7-17): fin-core edit 62-81 s -> 37-45 s;
`crates/fin` edit 22-29 s -> 7-16 s; cold builds about equal. **Trade-off.** A target dir about
doubles (4.9 -> 9.4 GB). The disk reaper drops incremental caches idle for 24 h. Never set
`CARGO_INCREMENTAL`: sccache then refuses every compile, C included.

**On real lane work** the change does not show. Seven days of transcripts on three machines,
split at the rollout (p50 min before -> after): `cargo test -p fin` 0.8 -> 1.6 (48 -> 22 runs),
1.2 -> 0.0 (19 -> 1), 0.5 -> 1.1 (86 -> 8). After the rollout most runs waited behind the
one-heavy-build-at-a-time wrapper, whose queue wait is inside the wall time, and the work moved
to loaded flake loops, so the runs are fewer and not comparable. The paired benchmark stands as
the evidence (`measure-agent-test-time.mjs --split <time>` gives such a split).

### 2026-11-28: typecheck under memory pressure (#854, a705841a5)

**Problem.** `tsc --noEmit -p apps/finisherd` (TypeScript 7.0.2, 2194 files) normally takes 8 s
wall, 30 s CPU and a 4.2 GB peak. Some runs stalled for 10, 25-37 and once 64 min on about a minute
of CPU, the worst on the lowest-memory machine. **Change.** When less than
`FIN_TYPECHECK_MIN_FREE_GIB` (default 6) is available, the gate runs each tsc with
`--singleThreaded` (about 2.1 GB, same diagnostics). Any run slower than `FIN_TYPECHECK_SLOW_S`
(default 120) logs its time and free memory, so the next stall leaves evidence. **Numbers** (whole
gate, idle 12-vCPU VM): 17 s default, 23 s single-threaded. **Trade-off.** 6 s more when memory
is short, against stalls of 10 min or more.

### 2026-11-28: target-dir hand-off touch (446c7a6e7)

**Problem.** Another lane found generated types from a different branch in its worktree: a shared
target dir had served stale crates. Cargo names a path crate's build without the worktree's path
and judges freshness by file times. A worktree whose files are older than the dir's last build
therefore reuses the other branch's crates, silently, tests included. Reproduced with a two-crate
workspace: the second worktree printed the first one's value. **Change.**
`scripts/dev/target-handoff.mjs` touches every tracked and untracked (not ignored) file. AGENTS.md
runs it at each hand-off. **Numbers** (idle 12-vCPU VM, `cargo test -p fin --no-run`): after the
touch 16 s (no-op 1 s, cold 58 s). Dependencies stay built.

### 2026-11-30: a ratchet on wall-clock waits in tests (f-harness-waits, in the queue)

**Problem.** Most flaky tests of the week failed only beside other tests under load: fixed
sleeps, real-time deadlines and timing asserts that a loaded machine overruns. **Change.**
`scripts/check-test-waits.mjs`, in the gates, counts such waits in each test file a change touches
and fails a file that has more than where the change starts (the merge base with the target).
A wait that is the test's point is marked `// wall-clock: <why>`. Shared harness waits take the
test's own timeout as their floor under load. **Numbers.** Not a speed change; it stops new
flakes, whose reruns and hunts cost lanes hours. **Trade-off.** A file that gains a wait needs a
condition or event to wait on instead. **A first design that failed.** A stored per-file baseline
raced the queue: twice, a wait that landed in the target while this branch waited failed the
branch's own check. Comparing each change with its own starting point has no such race.

### 2026-12-01: where a 138-minute land check went

**Problem.** A test-and-harness branch's check before queueing (`land submit` runs the full land
check, so a red branch never reaches the queue) took 137m50s against its 150 min limit.
**Anatomy** (14-vCPU VM, two heavy-build slots, about a dozen jobs waiting):

| Part | Minutes |
|---|---|
| Waiting for a build slot, fast stage | 25.7 |
| Fast stage (read-only gates) | 0.5 |
| Waiting for a build slot, full check | 80.5 |
| Full check: `rust build` | 19.1 |
| `vitest` (one flaky test, passed on its rerun in 23 s) | 12.2 |
| `gates` | 8.0 |
| `fin-node build` + `build:test` | 5.6 + 2.4 |
| `rust tests` (nextest) | 5.8 |
| wasm build + checks | 3.5 + 2.0 |
| plugin conformance, gate tests, rest | 3.1 |

About 163 min from submit to queued, 106 of them (65 %) waiting for a slot. The 19-minute build
was for a TypeScript-only change: the check builds in a fresh temporary tree, so every file is
new to cargo and all 40 workspace crates rebuilt, including 7 C codec crates. The queue runner
keeps one tree and, for small changes, rebuilds 1-3 crates in about 2 min (30 crates, 13-18 min,
after a fin-core change). **Next cut** (proposed to the land scripts' owner): one persistent tree
per machine for these checks, moved with `git checkout` so only changed files get new times,
used one check at a time beside the warm target dir. Expected about 17 min less build per
non-Rust check, and shorter slot holds, so less waiting for everyone. The wait itself (the full
check runs once before queueing and again in the queue) is a policy question.
**Status**: land's part is live on the 14-vCPU VM (opt-in, dotfiles 1a3a6de); the check's part is in
the queue. land keeps one checkout per repository, moves it to the target and merges the branch for
real (the queue runner's parent order), falls back to a temp checkout when a submodule pin changed on
both sides or attributes changed, and the check
skips its touch there only when a stamp in the warm dir says this checkout built it last and
completely (cleared when a check starts, written when land-check ran and passed). **A hazard found
on the way.** The touch made a fresh checkout safe only while checks ran one at a time. With two
build slots, two checks could build in the same warm dir at once, and one could take a crate the
other had built from different code as up to date: cargo records a crate's files relative to its
package root, and the crate's hash has no checkout path. Each check now holds its warm dir for its
whole run, with as many dirs as build slots (each a full warm build, tens of GB).
**Limit.** Since 2026-12-01 the limit starts when the slot is granted, and the wait has its own
4 h cap, so a busy machine no longer fails a check that never ran.

### 2026-12-01: fin-core's integration tests as one binary (#1047, f-1047-fincore-tests, 0d711ed0d)

**Problem.** A change to `fin-core` rebuilt its 149 integration-test binaries in release. Linking
was not the cost (the smallest binaries took 0.4-1.5 s in all): each binary recompiled the same
fin-core generics and test helpers at opt-level 3.
**Change.** `autotests = false`; `tests/all.rs` holds a `#[path]` mod line per test file and each
support module once (the files reach them as `crate::<name>`); the files stay where they were.
Own binaries: `align_memory` (its global allocator counts the whole process), `eval_corpus` and
`eval_range` (built for wasm32-wasip1 in CI), `seen_rev_props`. `check-test-binaries` fails a
`tests/*.rs` that no binary compiles.
**Measured** (pc-worker, 8 jobs, `touch src/lib.rs`, `cargo test --release -p fin-core --no-run`):

| | wall | CPU in test units |
|---|---|---|
| 149 binaries | 320 s | 2150 s |
| one binary + 4 | 117 s | about 75 s |

The same 1861 test names before and after (`cargo nextest list`); nextest 1861/1861 and plain
`cargo test` 5 of 5 green.

fin-store the same way (117 binaries; own binary: `backup_job`, which runs itself again with
`--exact <name>`, a filter a shared binary's module prefix would make match nothing; the gate
refuses a `current_exe` test in a shared binary): 180 s wall and 1197 CPU-s before, 72 s and 94
CPU-s after; the same 1584 names with and without `test-hooks`, nextest 1584/1584, plain
`cargo test` 5 of 5 green.

fin-workers (58 binaries; its tests run the worker binary, so they rebuild when a crate they link
changes, measured after `touch crates/fin-core/src/lib.rs`): 167 s wall and 592 CPU-s before,
104 s and 49 CPU-s after; the same 644 names, nextest 644/644, plain `cargo test` 5 of 5. Own
binaries: the host tests that run themselves again, install a global allocator or set the
environment (the gate refuses all three in a shared binary).

The whole workspace (`cargo test --release --no-run` after `touch crates/fin-core/src/lib.rs`,
what the land check builds): 1249 s wall and 9693 CPU-s on integration before the change, 882 s
and 6626 CPU-s with fin-core, fin-store and fin-workers merged; no merged binary is on the tail.
Next, by CPU in that build: fin, fin-node, fin-compositor, fin-wasm, fin-registry.

Four more crates landed together in `0d711ed0d`:

- `fin-plugin-api` (33 binaries; own binary: `manifest_freeze`, which the gates run by name): 59 ->
  28 s wall, 249 -> 19 CPU-s; the same 295 names, plain `cargo test` 5 of 5.
- `fin` (68 binaries, measured after a fin-core change, as its tests run the fin binary): 246 ->
  201 s wall, 453 -> 170 CPU-s; the same 967 names; with `FIN_REQUIRE_SERVER=1`, nextest 967/967
  and plain `cargo test` (every file's servers in one process) 5 of 5.
- `fin-registry` (19 binaries): 40 -> 17 s wall, 197 -> 12 CPU-s; the same 156 names, plain
  `cargo test` 5 of 5.
- `fin-compositor` (27 binaries; 19 as one binary; own binaries: `gpu`, which runs itself again,
  and the eight tests CI builds for wasm32-wasip1 by name): 38 -> 27 s wall, 245 -> 125 CPU-s;
  the same 355 names with and without the `reference` feature.

Not converted: `fin-node`, deliberately left as separate binaries because its tests compile `src/`
files via `#[path = "../src/..."]` and use `crate::<name>`, which one shared binary cannot give
each file.

**Decision.** Test files stay listed with explicit `mod` lines in `tests/all.rs`, guarded by the
`check-test-binaries` gate. A `build.rs`-generated list was rejected because it would hide the
test files from `cargo fmt` and `rust-analyzer`.

### 2026-12-02: feature unification between per-crate and workspace builds (#1048, not adopted)

**Question.** Does the land check rebuild crates that its workspace build already built, because
`cargo test -p X` resolves features differently, and would cargo-hakari or aligned invocations
win that back? **Method.** Each release cargo call of a full check, in order, as a unit graph
(`RUSTC_BOOTSTRAP=1 cargo … --unit-graph -Z unstable-options`, analysis only), each unit keyed as
cargo keys an artifact (package, target, mode, profile, features, dependencies' keys); then the
calls built for real with `--timings`, `CI=true`, `CARGO_BUILD_JOBS=3` on the 8-vCPU VM (load
about 4), cold and after touching fin-core, twice each, at `7b158c958` (before #1047). **Numbers** (seconds, medians; units are
the ones cargo compiled):

| Step | Cold | Units | fin-core edit | Units |
|---|---|---|---|---|
| `rust build` (`cargo test --release --no-run`) | 2447 (2195, 2699) | 1187 | 2019 (2000, 2038) | 874 |
| `rust fin-node` build | 225 | 70 | 150 | 15 |
| `rust fin-fetch` build | 21 | 20 | 6 | 5 |
| `rust fin-registry` build | 110 | 47 | 105 | 6 |
| `rust fin-codecs` build | 103 | 76 | 97 | 46 |
| plugin conformance build | 104 | 40 | 82 | 27 |

**Findings.** 41 of the 60 workspace libs are built more than once per check (102 extra builds,
fin-core 9 times). Most of it is deliberate: CI's separate lines exist to build with test-only
features (`test-hooks`, `testing`, `test-measurer`) that must never unify into the default members
(`check-test-hooks`), and dev-dependencies add more. The rest comes from a few third-party
features (`serde_json/raw_value`, `schemars/semver1`, `syn`'s, `cc/parallel`) that one graph has
and another lacks; they re-key every workspace crate above them. Perfect third-party unification
(hakari's best case, simulated, priced with the runs' per-unit times) would share 19 workspace
units after a fin-core edit (about 135 CPU-s, a minute of wall at most, inside the run-to-run
spread) and 211 units cold (about 695 CPU-s). The rust build is 91 % workspace CPU cold.
**Not adopted.** cargo-hakari 0.9.39 (tried, reverted): its workspace-hack put aws-lc-rs, ring,
rustls and proptest under every crate (fin-core's graph 180 crates) and broke fin-core's wasm32
build. `resolver = "1"` would unify `test-hooks` into shipped builds. One cargo call for the
`test-hooks` lines builds more (2381 -> 2418 units) and stops each crate building alone. The test
addon without `--target` saves about 265 CPU-s cold, nothing warm. **Left open** (L4, owner): on
Linux `rust fin-codecs` reruns the 353 tests `rust tests` already ran, 97 s of build after a
fin-core edit plus 47 s of tests, for the crate built in its own resolution.

### 2026-12-02: incremental gates (#1050)

**Problem.** A warm `pnpm gates` took 41-52 s even when nothing it reads had changed: a rerun
after a rejection, a revert, or a Rust-only change that still ran the 17 s typecheck.
**Change.** `scripts/gate-cache.mjs` keys each step by a sha256 over the step, the platform, Node,
the steering environment (`FIN_*`, `RUST*`, `CARGO_*` but the target dir), the content of the
working tree as it is on disk (`git ls-files -s`, with every path `git status` reports hashed from
disk; untracked files count, marked as such, ignored ones do not), what pnpm last installed
(`node_modules/.pnpm/lock.yaml`) and the range's commits. A passed step leaves
an empty file named by its key in `~/.cache/finisher/gates` (shared by worktrees, pruned after 14
days); a later run at the same key skips it and names it. A step can declare narrower inputs: the
typecheck reads no `.rs` or `.md` files, the Rust format check only `.rs`, `.toml`, `Cargo.lock` and
`scripts/`; a declared step also ignores history. A step is marked green only when its inputs are
the same after the run as before it. Off in CI and the land check (`CI` set; land-check.sh exports
`CI=true`), for `--fast` and `--scope`, with `FIN_GATES_CACHE=0`, during a merge conflict, when
a submodule has changes of its own and with an untracked directory (a nested repository); cargo
deny (network advisories) and check-pack-files (`pnpm pack` lists ignored build outputs) are never
cached.
**Numbers** (M-series Mac, warm target dir, one sample each, other lanes' work beside it): no
change 41-52 s -> 0-1 s; after reverting an edit 1 s; one `crates/fin-text` file 52 s -> 35 and
39 s (typecheck skipped); one `apps/finisherd` file 41 s -> 36 s (the format check skipped).
Serially the warm steps sum to 55 s, of which typecheck is 17 s and the format check 6.6 s; every
cargo step is under 1.1 s warm, so cargo's own fingerprints already make them cheap and the cache
does not narrow them. **Trade-off.** Every undeclared step keys on the whole tree and the range,
so a commit (a new HEAD) reruns them even when the tree is unchanged; narrowing one more step means
reading what it opens, which is where a wrong declaration would hide a failure. Ignored files
other than the install record are not keyed, and a file edited and put back during a run is not
seen.

### 2026-12-04: the client gates' skew cache, per build (d9c006286)

**Problem.** The client gates' skew cache (#317) hit once in 19 runner checks (1-2 Dec): it held
one entry per key, which every check overwrote with its own build whether or not the batch landed,
so a red batch or a check killed in its build left the next one nothing to use. A miss costs the
client gates step 25-30 min, the land check's long pole. **Change.** Each build is its own entry
(key and the commit it was built from); a hit is the most recent landed one with the same exports,
and the pinned client is an entry of its own, keyed by the pin and its recipe. **Numbers** (7
runner checks after it landed): 2 hits, client gates 6m14s and 6m54s; 5 misses, 24-28 min, each of
which still hit the pinned client. The misses: 1 cold cache, 1 after a red batch, 3 where the
export surface changed, which changes the key by design (#317).

### 2026-12-04: what a vitest test pays in its fixtures (A+B d63d8ef60, C(1) f-console-inproc)

**Problem.** Per-test cost in the slowest finisherd files came from three fixture causes, not the
code under test: (A) the probe plugin fixture ignored shutdown, so every test that started it paid
the host's 2 s grace before the kill; (B) the fake Claude's `mcp_wait` slept 1 s instead of waking
on the handshake's answer; (C) each test that started a server spawned `node src/main.ts`, whose
cold load of the server graph costs about 1.1 CPU-s. **Change.** (A) the fixture exits on
shutdown; (B) `mcp_wait` wakes only on a handshake answer; (C), first file: `console.test.ts` runs
its server in-process (`AgentServer`, its own server data and socket), and the two tests that prove
the process itself (`serve` from the command line, the graceful stop's exit) still spawn it.
**Numbers** (pc-worker, land runner beside it): A+B, one sample each: `agent-claude-session`
103.5 -> 75.2 s, `plugins-hooks` 68.2 -> 52.4 s. C, `console.test.ts`, 26 tests, three runs
interleaved before/after: 59.0, 46.5, 56.9 s -> 37.1, 25.3, 29.2 s (median 56.9 -> 29.2 s).
**Trade-off.** An in-process server shares the test worker's process: its environment switches
are stubbed per test, and anything about the process (exit codes, signals, what it reads at
start) stays in the spawned tests. The other 27 files that spawn a server per test are next, one
per file.

### 2026-12-04: seven more files run their server in-process (C(1) continued, f-inproc-servers)

**Problem.** The same cause as C(1), in the seven slowest of the other 27 files that spawn a
server (median land-check wall time 32-104 s each). **Change.** `console-plugin`, `project-list`,
`diagnostics`, `storage`, `diagnostics-principals`, `media-http` and `fonts` start `AgentServer`
in the worker, one commit per file. Two tests stay spawned because they prove the process (a third, below, for its peer): the
SIGKILLed server whose next start finds its session unclean (`diagnostics`), and the follower that
sees another process's lease and edits (`storage`). Windows spawns every one, as in C(1). Per-start
environment (the diagnostics consent switches, the fonts catalog read by fin-node's font manager
when the server opens it) is stubbed before the start. **Numbers** (pc-worker, load average 7-8,
one before and two after runs per file, whole-file wall time): console-plugin 40.3 -> 10.5/10.4 s,
project-list 32.1 -> 10.0/7.0, diagnostics 31.3 -> 20.1/13.9, storage 27.8 -> 25.2/23.6,
diagnostics-principals 8.4 -> 2.7/3.3, media-http 11.7 -> 6.9/11.6 (its two server tests 3.0 ->
0.7-1.1 s; the rest is the file's unit tests), fonts 12.1 -> 4.4/4.8; sum 163.7 -> 79.8/74.6 s.
**Trade-off.** A spawned server's `stop()` failed on anything the server printed to stdout; these
eight files (with `console.test.ts`) turn on `AgentServer.likeSpawned`, which fails `stop()` the
same way on `process.stdout` and the console's printing methods (native code writing to descriptor
1 itself is seen only by a spawned server; no crate the addon links prints to stdout), and on a
shutdown that fails, and closes the path worker as a spawned server's exit does. The diagnostics test of a known agent session's console
stays spawned too: its peer must be a process other than the server.

### 2026-12-05: nine more server files in-process (C(1) continued, f-inproc-rest)

**Change.** `server`, `websocket`, `keys`, `history-drop`, `media-folder-map`, `media-cache`,
`tx-via` and `analysis-rpc-adopt` start `AgentServer` (`likeSpawned`) where a test checks what a
server answers or writes; what proves the process stays spawned (its stderr, its exit on SIGTERM,
the lock file's pid, a second process over the same data, a failed start's code, the
`--preview-harness` and no-flag command lines, the client's peer pid in `protocol.test.ts`). The
discovery tests read `finisherd.json` from disk and connect to the socket it publishes.
**Numbers** (pc-worker at load average 12-35, so CPU time, user + sys, is the steadier measure;
one before, two after): websocket 12.6 -> 6.2 s, history-drop 10.1 -> 6.1, media-cache 9.6 ->
5.7, media-folder-map 7.5 -> 5.2, analysis-rpc-adopt 6.4 -> 5.1, keys 10.9 -> 9.5, tx-via 5.2 ->
4.8, server 39.2 -> 32.5 (its converted tests 1.6 -> 0.6 s each; its wall time is dominated by
the spawned lifecycle tests). **Trade-off.** As above.

## Dead ends

- **sccache across target dirs (Rust).** A crate with a build script gets
  `OUT_DIR=<target dir>` in its cache key, so a new `CARGO_TARGET_DIR` misses it and everything
  downstream of it. Isolated server: same dir 29/29 hits (48 s -> 8 s); new dir 8 misses, no gain.
  `SCCACHE_BASEDIRS` does not apply to Rust. C and C++ hit fine (80 %), which is why option A keeps
  sccache for C only.
- **One shared build dir for all lanes.** Stable cargo locks the whole build dir per build
  (`-Z fine-grain-locking` is nightly-only), so concurrent lanes would queue behind each other.
- **Store tests on a RAM disk on macOS** (plan Task 6). `cargo test -p fin-store`: 570 s and 517 s
  on the internal disk, 352 s and 350 s on a 4 GiB RAM disk, with nextest 138-140 s. Not adopted:
  it needs a RAM disk kept mounted by hand, and nextest on disk already beats cargo test on the RAM
  disk.
- **Release incremental in the land check.** 26m06s on vs 26m09s off for a fin-core range. That
  run still had sccache as `RUSTC_WRAPPER`, which disables incremental; it was not re-measured
  without it, and stays off.
- **Parallel typecheck configs.** Each tsc peaks at 4.2 GB, so running them side by side multiplies
  the peak and makes stalls likelier. `GOMEMLIMIT=2GiB` thrashed the collector (692 s). A pitfall:
  `--checkers 2` placed after `-p <config>` makes tsc check nothing and exit 0 in 0.03 s.
- **cargo-hakari for feature unification** (plan Task 13, #1048). The divergence it removes is
  third-party only and mostly a cold-build cost: at best about a minute of a warm check's Rust
  build and test steps. Its workspace-hack put aws-lc-rs, ring and proptest under every crate and
  broke the wasm32 builds.
- **Stale shared target dirs** were a hazard of the per-lane target dir, not a dead end. They are
  listed here because the shared dir looked free and was not. The hand-off touch fixes them.

## Open

- The land check: a persistent tree for the check before queueing (2026-12-01 entry); the
  build-slot wait.
- Rust: mold against rust-lld; one test binary for the remaining crates (#1047);
  `rust fin-codecs` rerunning what `rust tests` ran (2026-12-02 entry).
- TypeScript: the vitest pool (threads vs forks, isolation), sharding the slow analysis and media
  files (plan Task 9), caching the addon by source hash.
- gates: narrower inputs for more steps (the cache keys most of them on the whole tree and range).
