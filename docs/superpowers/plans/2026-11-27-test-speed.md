# Test and build speed for lanes — Implementation Plan

*Written 2026-11-27 (CET) by Lane F against integration `sp4c-edit-breadth` at `3f5749649`. Goal
(owner-approved 2026-11-27): cut the time lanes spend on tests and builds, measured, without
weakening, skipping or making flaky any test. Ownership split with L4: L4 owns
`scripts/land-check.sh`, `scripts/land-plan.mjs`, `scripts/check-golden-schema.mjs` and the land
check's own speed-up; this plan owns general cargo, vitest and gates speed. Changes to vitest's
global setups, `apps/finisherd/test/support/fresh-bins.ts`, `packages/fin-node/test/build.ts`,
Cargo profiles or `scripts/gates.mjs` are announced to L4 first, with numbers.*

**Rules.** Every tool is MIT, Apache or BSD licensed, development-only and never shipped. A change
to shared config (`.cargo/config.toml`, Cargo profiles, workspace test settings, dotfiles,
per-machine setup) goes to the owner with the measured gain and trade-off before it becomes the
default; repo-local opt-in scripts and test-file speedups that keep coverage do not. Each win is
benchmarked before and after on the same machine, and the numbers go in its commit.

## Measurements (2026-11-27)

Agent time on tests and builds, last 24 h, from Claude transcripts
(`scripts/dev/measure-agent-test-time.mjs`; wall time, inflated by load; Codex sessions and child
threads outside `~/.claude*/projects` are not counted):

| Machine | test/build h of active h | Top three |
|---|---|---|
| pc-worker-ubuntu | 25.5 of 72 | gates 3.6 h, addon build 3.4 h, `cargo test -p fin` 3.1 h |
| worker1 | 11.2 of 30 | addon build 3.3 h (avg 20 min), gates 2.2 h, clippy 0.9 h |
| olhapi-t3code | 14.0 of 35 | typecheck 3.9 h (avg 5 min), gates 2.0 h, addon build 1.4 h |
| worker2 | 3.9 of 22 | clippy 1.1 h, gates 1.0 h (land-check runs undercounted) |
| Mac (M4) | 20.6 of 51 | `cargo test -p fin-store` 10.9 h (271 runs), gates 1.5 h, addon 1.3 h |

Benchmarks on pc-worker-ubuntu (12 cores, load 6–23 from other lanes):

- **sccache gives ~0 Rust hits across target dirs.** A crate with a build script gets
  `OUT_DIR=<target dir>` in its cache key, so a new `CARGO_TARGET_DIR` misses it and everything
  downstream. Isolated server: same dir 29/29 hits (48 s → 8 s); new dir 8 misses, no gain.
  `SCCACHE_BASEDIRS` does not apply to Rust. C/C++ hits fine (80 %).
- **A shared cargo build-dir is not viable:** stable cargo locks the whole build dir per build
  (`-Z fine-grain-locking` is nightly), so concurrent lanes would queue.
- **Reusing a warm target dir from another worktree works:** `cargo test -p fin --no-run` 107 s
  cold vs 61 s into a dir another worktree had built (all third-party crates reused, 14 workspace
  crates rebuilt); switching back rebuilt 3.
- **`cargo test -p fin` run phase is serial:** 65 test binaries, sum 289 s ≈ wall 291 s (first
  run), later 139–169 s. **cargo-nextest: 78–106 s** for the same 937 tests, same result.
- **Addon:** cold production `build` 350 s; `build:test` after it 192 s; unchanged 4 s. Each
  variant is three release cargo calls (fin-node via napi, fin-workers, fin-sandbox-exec) with
  different features. L4 (worker2): three variants per vitest setup, 8 min after a core change.
- **Gates:** cold 573 s (cargo 358 s, node 214 s; top: clippy `fin-library` 122 s,
  check-generated-types 77 s, check-registry 55 s, wasm builds 30–51 s); warm 74 s, of which
  check-typecheck 23 s, check-error-ledger 12 s, check-rust-fmt 9 s, the rest ≤ 3 s each.
- **Already in place:** `debug = "line-tables-only"` (dev), Rust ≥ 1.90 links with rust-lld by
  default on x86_64 Linux, store tests on tmpfs on Linux.

### Task 1: nextest as the opt-in Rust test runner

`.config/nextest.toml` (no retries, no fail-fast, slow-test report at 60 s, never a terminate
timeout); `cargo nextest run -p <crate>` beside `cargo test`. Parity checked on pc-worker-ubuntu
for fin-errors, fin-core, fin-store, fin-media, fin-jobs, fin-workers, fin-compositor, fin-node and
fin: the same tests pass and the same fail (four integration-red tests fail alike). Two count gaps
were the comparison's, not nextest's: `host_cgroup` tests re-exec themselves and each child prints
a `test result` line under `cargo test`; fin-node's lib is `test = false`. Doctests (nextest skips
them): fin-core 8 in 3 s, the others none; run `cargo test --doc -p <crate>` where a crate has them.
Alternating runs (nextest, cargo test, cargo test, nextest; load in brackets):

| Crate | nextest | cargo test |
|---|---|---|
| fin-store | 102 s (16.6), 155 s (17.6) | 321 s (9.6), 421 s (1.7) |
| fin-workers | 112 s (28.4), 109 s (7.4) | 198 s (21.6), 208 s (8.1) |
| fin-compositor | 89 s (15.7), 99 s (12.4) | 204 s (11.1), 197 s (9.2) |
| fin-core | 23 s (12.8), 29 s (11.5) | 51 s (14.5), 61 s (8.6) |
| fin | 78-106 s | 139-202 s |

Mac (M4, lane a, load ~1.7, `cargo nextest run -p fin-store`, 1566 passed, 4 skipped every run):
on disk 517-570 s (cargo test) -> 307-318 s; on a 4 GiB RAM disk 350-352 s -> 138-140 s.

Installed fleet-wide through the dotfiles mise config (owner yes, 2026-11-28; pinned 0.9.152).
land-check runs Rust tests through nextest when it is installed (L4, merged d66d5343f).
pc-worker-ubuntu's queue runner, code checks with a real rust build: rust tests p50 11.2 min
(n=5, 28 Nov, cargo test) -> 5.7 min (n=34, after 28 Nov 21:37 CET, nextest); only indicative,
since the before side is one afternoon and each check tests the crates its change reaches.

### Task 2: the fin-node addon after a Rust change

Measure the realistic case (edit fin-core, then a vitest file) and the three-variant cost. Try, one
at a time: building the test variant's three binaries in one cargo call where features allow; a
release profile for the test addon with `incremental = true` (and `codegen-units` raised); skipping
a variant a run does not load. Profile changes go to the owner and L4 first. Done: before/after for
"edit fin-core, run one vitest file".

### Task 3: gates in parallel

Run the independent read-only node checks concurrently (bounded by cores), keep cargo steps
serial (they share the cargo lock), keep output grouped per step and the summary identical. Verify
each check writes nothing (or only to its own temp dir) before it joins the parallel set. Tell L4
first. Done: warm and cold gates before/after.

### Task 4: typecheck without stalls

Measured on pc-worker-ubuntu, `tsc --noEmit -p apps/finisherd` (TypeScript 7.0.2, 2194 files):
default threads usually 8 s wall, 30 s CPU, 4.2 GB peak; `--singleThreaded` 14-21 s, 2.1 GB;
`--checkers 2` 33 s (one run); but default runs also stalled: 618 s wall on 73 s CPU, and others of
25-37 min (olhapi-t3code's worst: 64 min). `GOMEMLIMIT=2GiB` thrashes the collector (692 s, 506 s
CPU): the live heap is above 2 GB. So running the gate's configs in parallel would multiply the
peak and is dropped. No stall in 2 h of sampling on pc-worker-ubuntu; the worst ones were on the
low-memory olhapi-t3code. So the gate now runs each tsc `--singleThreaded` when less than
`FIN_TYPECHECK_MIN_FREE_GIB` (default 6) is available, and logs any tsc slower than
`FIN_TYPECHECK_SLOW_S` (default 120) with the free memory before and after, so the next stall leaves
evidence. Whole gate on idle pc-worker-ubuntu: 17 s default, 23 s single-threaded. Pitfall found: `--checkers 2` placed after
`-p <config>` makes tsc check nothing and exit 0 in 0.03 s (before `-p` it works; `--singleThreaded`
works either way); the gate passes `-p` last.

### Task 5: keep target dirs warm across a lane's tasks

Propose to the owner: one target dir per lane (not per task), reused by the lane's worktrees one
at a time, never two at once (AGENTS.md's stale-binary rule). Measured: 107 s → 61 s for
`cargo test -p fin --no-run`, more for release and wasm. Needs lanes.md / AGENTS.md wording.
Hazard found after it landed (another lane): cargo names a path crate's build without the
worktree's path and judges it fresh by file times, so a worktree whose files are older than the
dir's last build silently reuses the other branch's crates (reproduced with a 2-crate workspace).
Each hand-off now runs `scripts/dev/target-handoff.mjs`, which touches the worktree's files:
afterwards `cargo test -p fin --no-run` rebuilt in 16 s (no-op 1 s, cold 58 s, idle 12-core Linux).

### Task 6: store tests on a RAM disk on macOS

The Linux runner (`scripts/tmpfs-test-runner.sh`) puts test temp dirs on tmpfs; macOS has none, and
`cargo test -p fin-store` took 10.9 h on the Mac in a day. Add an opt-in macOS path (a RAM disk the
runner script finds, never created without asking) and measure on the Mac (through lane a or e).

**Outcome (2026-11-28): not adopted.** Built and measured on an M4 Mac: the runner pointed test
binaries' `TMPDIR` at an hdiutil `ram://` volume mounted by hand, and changed nothing without one.
`cargo test -p fin-store` took 570 s and 517 s on the internal disk, 352 s and 350 s on a 4 GiB RAM
disk (about 35 % faster); the suite peaked at 89 MiB on the disk and free memory stayed at 50 % or
more. Linux behaviour was unchanged. The owner chose not to add the macOS runner line to
`.cargo/config.toml`: the gain needs a RAM disk kept mounted on the Mac, so the runner stays
Linux-only.

### Task 7: incremental builds for the edit-test loop

Owner chose option A (2026-11-28): dev-profile incremental, sccache for C/C++ only (no
`RUSTC_WRAPPER`), one persistent target dir per lane (Task 5). Findings that shaped it: sccache only
passes incremental rustc compiles through (uncached), and refuses every compile, C included, when
`CARGO_INCREMENTAL` is in the environment, so incremental comes from dropping the dotfiles' `[build] incremental = false` (which
overrides every profile); sccache is the host triple's `CC_<triple>`/`CXX_<triple>` so wasm builds
keep their own compiler. Paired on pc-worker-ubuntu (`cargo test -p fin --no-run`, alternating in
one load window, load 7-17): a fin-core edit 62-81 s -> 37-45 s; a `crates/fin` edit 22-29 s ->
7-16 s; cold builds about equal; a target dir 4.9 -> 9.4 GB. Piloted on pc-worker-ubuntu by a
hostname gate in the dotfiles (`env.sh.tmpl`, `dot_cargo/config.toml.tmpl`), then on every machine
from 2026-11-28 12:52 CET (Windows has its own profile script).

Real lane work does not isolate the change. `measure-agent-test-time.mjs --split` over 7 days of
transcripts (worker1, worker2, olhapi-t3code; p50 minutes before -> after): `cargo test -p fin`
0.8 -> 1.6 (48 -> 22 runs), 1.2 -> 0.0 (19 -> 1), 0.5 -> 1.1 (86 -> 8); `cargo test -p fin-store`
0.2 -> 0.0 on t3code (47 -> 15) but 0.4 -> 2.6 on worker1 (61 -> 4). After the rollout most runs
sit behind `heavy`, whose queue wait is inside the wall time, and the work moved to loaded flake
loops, so the runs are fewer and not comparable. The paired benchmark above is the evidence for
option A; its cost is about twice the target-dir size.

### Task 8: measurement coverage

Extend `scripts/dev/measure-agent-test-time.mjs` to Codex session logs and T3 child threads, so
fleet numbers include delegated runs, and re-measure the fleet after Tasks 1–7 land.

### Task 9: the slow vitest files

Single files cost 5-28 min each in lanes' transcripts: `workspace-watch.test.ts` (avg 19 min, max
28), `speech-tasks.test.ts` (5, max 16), and on worker1 `analysis-catalog`, `analysis-stage`,
`analysis-api` and `media-encoder-quality` (6-13 min). Profile each one alone on a quiet machine
with the addon already built (`FIN_NODE_TEST_PREBUILT=1` once L4's build.ts change is in): how much
is the global setup, server start-up, real media or model work, fixed waits or polling, and the
tests themselves. Then cut what is not the test (shared fixtures, a started server reused within
the file, waits replaced by the event they wait for), never a test or an assertion, and split a
file only where its tests are independent. Done: before/after per file on one machine, the same
tests passing.

## Round 2 (owner direction 2026-11-28 16:20)

Test speed is an ongoing priority. Every change gets a dated entry in
`docs/engineering/test-speed.md` (problem, change, commit, before/after, method, trade-off), with
machines named generically. Same rules as above: measure before and after the same way, and
shared config goes to the owner with numbers.

### Task 10: the land check's Rust tests on nextest, and its per-step times

With L4, which owns the land check's scripts: run the build-once test binaries through
`cargo nextest run` (doctests separately). Record per-step times (`rust build`,
`fin-node build:test`, `rust tests`, vitest, gates) for 3-4 entries on the new 14-vCPU runner
before and after, with the first entry after a change counted as the one-off.

### Task 11: mold against rust-lld on Linux

rust-lld is already the default linker on x86_64 Linux. Measure mold (MIT) with clang as the
driver on the link-heavy targets (`cargo test -p fin --no-run` after a `crates/fin` edit, the
test addon, `cargo nextest run -p fin-store`'s build), warm and after a one-line edit. Adopt only
if the link step shrinks by a margin that shows in wall time.

**Outcome (2026-12-02): not adopted.** Measured `mold 3.0.0` (MIT, unpacked without root from the
official x86_64-linux release tarball published 2026-10-05) against default `rust-lld` (`LLD 23.1.1`,
`rustc 1.99.1`) on a 6-vCPU Linux VM under `heavy` (`CARGO_BUILD_JOBS=3`, `CPUQuota=300%`),
alternating runs (`lld, mold, mold, lld, lld, mold`, n=3 per linker per case) in one warm target
dir via a thin C `cc`-driver wrapper that timed every link invocation without invalidating crate
fingerprints. `clang` is not installed on the host, so `gcc 15.2.0` (which supports `-fuse-ld=mold`
natively and is already `rustc`'s default driver for `rust-lld`) drove both linkers; `readelf -p
.comment` verified `LLD 23.1.1` vs `mold 3.0.0` on every target.

| Target (1-line edit unless noted) | Links | `rust-lld` wall median (range) | `mold 3.0.0` wall median (range) | Link sum med (`lld` -> `mold`) |
|---|---:|---:|---:|---:|
| `cargo test -p fin --no-run` (warm) | 0 | 0.36 s (0.35-0.49 s) | 0.38 s (0.38-0.39 s) | 0.00 -> 0.00 s |
| `cargo test -p fin --no-run` (`main.rs` edit) | 2 | 10.10 s (9.97-10.25 s) | 9.76 s (9.67-9.88 s) | 1.41 -> 1.07 s |
| `cargo test -p fin --no-run` (`test_hooks_marker.rs` edit) | 70 | 32.11 s (31.85-32.49 s) | 32.67 s (31.89-32.82 s) | 39.98 -> 32.02 s |
| Test addon `build:test` (warm) | 0 | 0.80 s (0.79-0.84 s) | 0.79 s (0.79-0.83 s) | 0.00 -> 0.00 s |
| Test addon `build:test` (`fin-node/src/lib.rs` edit, 70 MB `.node`) | 1 | 18.93 s (18.73-19.48 s) | 18.44 s (18.42-18.64 s) | 0.36 -> 0.23 s |
| Test addon `build:test` (`fin-workers/src/main.rs` edit, 45 MB bin) | 1 | 2.01 s (1.97-2.01 s) | 1.90 s (1.88-1.94 s) | 0.25 -> 0.17 s |
| `cargo nextest run -p fin-store --no-run` (warm) | 0 | 1.28 s (1.27-1.52 s) | 1.32 s (1.28-1.38 s) | 0.00 -> 0.00 s |
| `cargo nextest run -p fin-store --no-run` (`fin-store/src/lib.rs` edit) | 120 | 45.45 s (43.96-45.59 s) | 48.37 s (47.27-49.42 s) | 70.23 -> 63.25 s |

`rust-lld` already links the 70 MB test addon in 0.36 s and the 45 MB `fin-workers` binary in
0.25 s; `mold` trims 0.09-0.34 s on single- and two-binary edits (under 4% of wall time). On the
many-binary link storms (`fin` 70 links, `fin-store` 120 links), `mold` cut summed per-link time
by 10-20% but wall time stayed flat or regressed (+0.56 s on `fin`, +2.92 s on `fin-store`)
because `mold` spawns parallel threads per link (defaulting to host `nproc`) and oversubscribes
`heavy`'s 300% CPU quota alongside `-j 3` `rustc` jobs. Keeping `rust-lld` as the Linux default
avoids adding a new host tool for no measurable wall-time gain.

### Task 12: the slowest integration-test binaries

List each crate's test binaries by build and run time (`cargo build --timings`, nextest's
per-binary times). Where one integration-test file dominates the link or run time, try merging
small test files into one binary (fewer links) or splitting a huge one (more parallelism), without
dropping a test. Report before/after per crate.

### Task 13: feature unification between per-crate and workspace builds

Measure how often `cargo test -p X` rebuilds crates that a workspace build already built, because
features resolve differently. Evaluate cargo-hakari (Apache-2.0/MIT) and its workspace-hack crate
against the rebuild time it saves and the upkeep it costs (a generated crate checked by the gates).

**Outcome (2026-12-02, #1048): measured, nothing adopted.** Method: each of the land check's
release cargo calls, in its order, as a unit graph (`cargo … --unit-graph -Z unstable-options`
under `RUSTC_BOOTSTRAP=1`, analysis only), with every unit keyed as cargo keys an artifact
(package, target, mode, profile, features, and its dependencies' keys); then the same calls built
for real with `--timings` (8-vCPU VM, `CARGO_BUILD_JOBS=3`, `CI=true`), cold and after a fin-core
edit. The divergence is real: of 60 workspace libs, 41 are built more than once in one full check
(102 extra builds; fin-core 9 times). Two causes. (1) The test-only workspace features
(`test-hooks`, `testing`, `test-measurer`, `test-http`) and dev-dependency unification: the
default members' build has them, CI's separate lines (`rust fin-node`, `fin-fetch`,
`fin-registry`, `fin-codecs`, plugin conformance) each resolve their own set, and
`check-test-hooks` exists so they never meet. (2) A handful of third-party features
(`serde_json/raw_value`, `schemars/semver1`, `syn`'s, `libc`'s, `cc/parallel`) that one graph has
and another lacks, which re-keys every workspace crate above them even with the same own features.
Only (2) is unification's to fix, and it is small: the rust build is 91 % workspace CPU (7395 of
8086 CPU-s cold). After a fin-core edit the separate lines' builds take 440 s beside the rust
build's 2019 s (medians of two); a perfect third-party unification (hakari's best case, simulated
on the unit graph, priced with the runs' per-unit times) would share 19 workspace units, about
135 CPU-s, a minute of wall at most, inside the run-to-run spread. Cold, it would share 211 units,
about 695 CPU-s of the rust build and test steps. Rejected: **cargo-hakari** (0.9.39 tried, then
reverted): its workspace-hack made every crate depend on the union (fin-core's normal graph grew to
180 crates, with aws-lc-rs, ring, rustls and proptest) and fin-core's wasm32 build failed on
aws-lc-sys; making it fit needs per-crate excludes and a tool on every machine, for the cold-only
gain above. **`resolver = "1"`**: it unifies dev-dependencies into shipped builds, so the
`test-hooks` features reach fin and fin-node. **One cargo call for the three `test-hooks` lines**:
more units (2381 -> 2418: every test target of fin-node and fin-registry) and each crate no longer
builds alone, which is what those lines check. **The test addon without `--target`**: shares its
units with host builds, but only about 265 CPU-s cold and two workspace units warm. Open for L4
and the owner: on Linux `rust fin-codecs` reruns the 353 fin-codecs tests `rust tests` already ran
(fin-codecs gets `testing` in the default members' build too), 97 s of build after a fin-core edit
plus 47 s of tests; its only extra is the crate built in its own resolution. The cost that is left
is the workspace's own: 808 integration-test binaries in the rust build at the measured base
(`7b158c958`; Task 12, where #1047 has since folded fin-core's 149 into one).

### Task 14: the vitest pool and isolation

Measure the vitest version in use (and the newest one past the 7-day hold) with `pool: threads`
against `forks`, `isolate` on and off where tests allow it, and file parallelism. Run on the full
suite and on the slow files of Task 9, and check that the same tests pass. Shard the slow analysis
and media files only where their tests are independent.

**Outcome 2026-12-02 (#1049): not adopted — keep defaults (`vitest 5.0.5`, `pool: forks`,
`isolate: true`, `fileParallelism: true`, no sharding).**

First measured on a shared, thermally limited 6-vCPU VM through `heavy` (3 workers, load 2-3.6),
vitest 5.0.5, Task 9's six slow files together, 3 runs each (every run 98 passed and 5 skipped):

| Config (6-vCPU VM, 5.0.5 slow6) | Median | Range |
|---|---|---|
| forks, isolate (default) | 20.9 s | 20.7-22.7 s |
| forks, no isolate | 20.8 s | 20.6-21.1 s |
| threads, isolate | 21.3 s | 21.2-21.8 s |
| threads, no isolate | 21.2 s | 21.0-21.4 s |
| forks, isolate, no file parallelism | 31.8 s | 31.8-31.9 s |

Full suite (647 test files: 643 passed, 4 skipped; 9956 tests: 9891 passed, 1 expected fail, 63
skipped, 1 todo) and vitest 5.1.1 measured on a low-memory 8-vCPU Linux VM through `heavy`
(`--maxWorkers=3`, `TMPDIR=/tmp`, `CPUQuota=300%`, `MemoryMax=8G`):

| Version & Config (8-vCPU VM, full suite) | Median | Range | Result |
|---|---|---|---|
| 5.0.5 — forks, isolate (default) | 2158.7 s | 2087.6-2229.8 s (load 2.5-7.4) | PASS 2/2 (643/4 files, 9891/1/63/1 tests; 95% tests, 5% import) |
| 5.0.5 — forks, no isolate | — (OOM) | ~1178-1315 s to OOM | FAIL + OOM 2/2 (30 tests failed in 4 files, then systemd `oom-kill` at 8 GiB ~20 min in) |
| 5.0.5 — threads, isolate | — (timeout) | ~3450 s aborted; 300 s cap | FAIL + TIMEOUT 2/2 (717+ failures across 63 files in 58 min; 187+ in 5 min cap) |
| 5.0.5 — threads, no isolate | — (timeout) | 1200 s cap; 300 s cap | FAIL + TIMEOUT 2/2 (504+ failures in 20 min cap; 187+ in 5 min cap) |
| 5.1.1 — forks, isolate | 2119.6 s | 2089.8-2149.4 s (load 5.9-9.4) | 1 flake / 1 PASS (r1: 1 fail in `binding.test.ts`; r2: full pass; 95% tests, 5% import) |

Same-machine comparison on Task 9's six slow files (8-vCPU VM, `--maxWorkers=3`, interleaved,
3 runs each, every run 6 files, 98 passed, 5 skipped; 5.1.1 passed `pnpm check:npm-age` with all
251 locked packages ≥7 days old):

| Version & Config (8-vCPU VM, slow6) | Median | Range | Result |
|---|---|---|---|
| 5.0.5 — forks, isolate | 31.3 s | 26.8-31.6 s (load 4.3-8.0) | PASS 3/3 |
| 5.0.5 — threads, isolate | 30.3 s | 27.6-31.8 s (load 4.6-8.0) | PASS 3/3 |
| 5.1.1 — forks, isolate | 27.5 s | 27.2-41.8 s (load 3.9-10.7) | PASS 3/3 |
| 5.1.1 — threads, isolate | 28.8 s | 24.2-47.4 s (load 6.3-10.7) | PASS 3/3 |

**Why nothing was adopted:**
- **`pool: threads` breaks the full suite.** `finisherd` calls `process.umask()` during boot, which
  Node.js forbids inside `worker_threads` (`TypeError: Setting process.umask() is not supported in
  workers`, failing 42/43 tests in `agent-auto-merge.test.ts` and 717+ tests across the suite, plus
  60 s hook timeouts and leaked `fin-workers watchdog` children pinned to the shared worker-thread
  main PID). Task 9's six slow files only passed on `threads` because they did not hit that path.
- **`isolate: false` corrupts state and OOMs.** Shared module state leaks finalized SQLite handles
  (`Error: statement has been finalized` in `PluginTables.installed`, `apps/finisherd/src/plugins/tables.ts:298`),
  deterministically failing 30 tests across `analysis-kind.test.ts` (16),
  `plugins-calls-analysis.test.ts` (11), `agent-claude-account.test.ts` (2), and
  `guard-run.test.ts` (1), and retained per-file state hits `heavy`'s 8 GiB `MemoryMax` cgroup
  limit ~20 min into the suite.
- **`fileParallelism: false` regresses** by +52 % on the slow-file slice (20.9 s -> 31.8 s).
- **`vitest 5.1.1` gives no clear win.** Both 5.0.5 and 5.1.1 spend 95 % of wall time inside tests
  and 5 % in imports; full-suite medians differ by <2 % within load noise (2158.7 s vs 2119.6 s,
  overlapping ranges), slow-file ranges overlap under host load, and 5.1.1 hit a lease flake in
  `packages/fin-node/test/binding.test.ts` on run 1.
- **No sharding needed.** None of Task 9's six files are in the full suite's top 15 slowest files
  (`analysis-stage` is ~18 s; the slowest file overall is `agent-claude-session.test.ts` at 166 s,
  under 8 % of total wall time).

**Pitfall:** run with a short `TMPDIR` (e.g. `/tmp`). Under a long agent-harness `TMPDIR`,
finisherd refuses its socket path (`SOCKET_PATH_TOO_LONG`, 108 bytes), and the full suite fails
878 tests and takes 68 min, mostly hooks waiting out their 60 s timeout.

### Task 15: incremental gates

Skip a gate step whose inputs are unchanged since the last green run on the same tree state
(a content hash of the files it reads, kept outside the checkout). Never skip in CI or in the land
check. Measure warm gates after a one-file TypeScript change and after a one-file Rust change.

- As built (#1050): `scripts/gate-cache.mjs`, called from `gates.mjs` after the step selection. A
  step's key is the step, platform, Node, the steering environment, the on-disk content of the
  files it reads and (unless it declares `inputs`) the range's commits; a green run leaves its key in
  `~/.cache/finisher/gates` (`FIN_GATES_CACHE_DIR`). `inputs` sets: `not-rust` (typecheck), `rust-fmt`
  (the format check); `cache: false` (check-pack-files). The key also holds untracked files (marked)
  and `node_modules/.pnpm/lock.yaml`. Off in CI and the land check (`CI`, `LAND_HEAD`), for
  `--fast`/`--scope`, with `FIN_GATES_CACHE=0`, on a conflicted tree, a submodule with its own
  changes or an untracked directory; cargo deny never.
  Measured: unchanged 41-52 s -> 0-1 s; one Rust file 52 s -> 35-39 s; one TypeScript file
  41 s -> 36 s (docs/engineering/test-speed.md, 2026-12-02).
