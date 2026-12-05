#!/usr/bin/env bash
# The merge queue's check (land-runner runs it in its clone at the merged commit, as
# `bash -e -o pipefail scripts/land-check.sh`): the gates, the golden-schema check, and the cargo,
# wasm and vitest tests of what the range touches and its dependents (scripts/land-plan.mjs says
# which and why). It never commits, checks out or edits tracked files; under land-runner or the
# presubmit (LAND_HEAD set) it resets a broken submodule to its pin (scripts/land-submodules.sh).
#
# Inputs (exported by land-runner): LAND_BASE (the target before), LAND_HEAD (the merged commit,
# HEAD), LAND_CHANGED_FILES (a file listing `git diff --name-only base head`), LAND_FAILURES_OUT
# (optional: where to write the failure summary, scripts/land-blame.mjs's `failures`: JSON
# {steps, rustCrates, vitestFiles, other} of what still failed after the reruns, empty on a pass;
# removed at the start, so a check that dies before its end leaves none). By hand, in any
# checkout: LAND_BASE defaults to the merge base of HEAD and the first remote's copy of LAND_TARGET
# (default sp4c-edit-breadth), LAND_HEAD to HEAD, the changed files to that diff:
#   LAND_CHECK_PLAN=1 bash scripts/land-check.sh               # print the plan and exit
#   LAND_BASE=<rev> bash scripts/land-check.sh                 # run it
# LAND_CHECK_SCOPE=diff (set only by land submit's presubmit check, land-presubmit-check.sh; the merge
# queue's runner never sets it, so its check is the one full gate) runs the same plan with three
# things narrowed to the range: in the gates step, cargo deny only when Cargo.lock or deny.toml
# changed, the typecheck only when a TypeScript package or a declaration file is changed, and the
# wasm32 builds and clippy lines of gates.mjs only for the selected crates; and the clippy step lints
# the selected crates (`-p`, with and without --all-targets, the latter for its default members)
# instead of `--workspace` and all the default members. A range that changes the gate wiring
# (land-plan.mjs GATE_WIRING: gates.mjs, the land scripts, deny.toml…) runs the full scope anyway,
# and a Cargo.lock or deny.toml change is never docs-only. Every other step (the node gate checks,
# the builds, the tests the range selects, doc tests, wasm, plugin conformance) is as the runner runs it.
# Settings: LAND_CARGO_TARGET_DIR (default <root>/land-check-<hash of this checkout's path>: kept
# between landings, so builds are incremental, and never shared with another checkout; the root is
# the host's LAND_PRESUBMIT_TARGET_ROOT, from presubmit.env too, else ~/.cache/fin-targets:
# scripts/land-target-root.sh),
# LAND_TARGET_MAX_GB (default 60: above it the incremental caches go, then the whole target dir),
# LAND_CACHE_DIR (default ~/.cache/fin-land: the warmed font cache, one per font catalog, unused
# ones pruned after 30 days, and the wasm-bindgen CLI of the locked version), LAND_MIN_FREE_GB
# (default 25: below it the check fails at once, a problem of the machine, not of the landing),
# LAND_BUILD_GROWTH_GB (default 20: what the check's own builds add to the target dir's disk before
# the client gates run; a plan with client gates needs FIN_SKEW_MIN_FREE_GB, the skew builds' floor
# (default 25), plus this much free there up front, so a short disk requeues in seconds instead of
# failing the skew builds 40 minutes in; the summary logs the free disk at the end, to tune it),
# LAND_RELEASE_INCREMENTAL=1 (incremental release builds for the check only; off by default: on a
# fin-core change the default members' test build took 26m06s with it and 26m09s without, and its
# caches cost disk), LAND_RUST_JOBS (test binaries run at once, default 1),
# LAND_CHECK_SERIAL=1 (run a group's steps one after another, as CI does). The default runs
# the Rust test binaries beside vitest: about 10 minutes less on a fin-core range, nothing either
# writes is read by the other mid-run (vitest's setup builds are no-ops by then), at the price of
# more load on timing-bound tests (#859), LAND_CHECK_NO_RERUN=1 (see below), LAND_CHECK_FAIL_FAST=1 (stop at the first failing step; by default every step runs and the
# check fails at the end).
# Exit status: 0 passed; 1 a step failed (the branch's fault); 75 (EX_TEMPFAIL) the machine is not fit: the
# preflight, the disk step, or every failed step exited 75 (a step's own machine fault, e.g. the skew
# builds' disk floor), and land-runner requeues the batch. One failed step that exited anything else,
# or was killed, makes it 1. A step that exited 75 is never rerun (a machine fault is not a flake).
# Rust tests run through cargo-nextest when it is installed (scripts/land-nextest.mjs), for speed:
# the binaries are CI's, but each test runs in its own process, which can differ from CI's
# `cargo test` for tests that share in-process state. LAND_RUST_RUNNER=cargo runs the binaries
# themselves, CI's exact runner; LAND_RUST_RUNNER=nextest requires nextest (no fallback).
# Reruns: when `rust tests` or `vitest` fails, what failed (those test binaries, those test files)
# runs again once, serially, after the group, with nothing else running; the step passes if all
# of it passes then and the rerun exits 0. A vitest run that reported an error outside any test
# file (unhandled errors, a crashed worker) is not rerun: the rerun could not see it again. A deterministic failure fails twice and still rejects; only a test that fails
# under the group's load and passes alone is absorbed, and never silently: its summary line reads
# `ok (N failed then passed on rerun: …)`, the log has a `FLAKY: …` block for each, and the last
# lines of the output (what land-runner mails on a rejection) list them. Gates, clippy, builds
# and the golden check never rerun. LAND_CHECK_NO_RERUN=1 turns reruns off.
# As CI: CI=true; on the gates step alone, FIN_GATE_BASE/FIN_GATE_HEAD = the range (the commit-message,
# error-ledger, registry and SDK-surface gates) and FIN_SKEW_PIN_MAINLINE=1 under land-runner (LAND_ENTRIES set: the
# merged commit is the integration branch's next head).
# Client gates (when the plan has the "client gates" step: scripts/land-client-gates.mjs): the
# client-path and skew specs in all three shells, then check-client-gates.mjs --report, as
# preview.yml's client-gates job. Their tools (Playwright's headless shell, Electron, the open-codecs
# ffmpeg) are fetched by the setup step "client-gates tools" into LAND_CACHE_DIR and checked; a
# machine without lavapipe or a library the shells load fails there at once, exit 75. The step runs
# in the tests group, its cargo work in <target>/client-gates with LAND_CLIENT_GATES_JOBS (default
# 4) jobs; its skew builds are kept in LAND_CACHE_DIR/skew3 (land-skew-cache.mjs: the pinned client by
# its pin, the servers one step ahead one entry per build, a landed one used before rebuilding;
# only land-runner writes it, other checks read).
# Needs Node and pnpm, the Rust toolchain, cmake and nasm, cargo-deny and, for the GPU tests,
# lavapipe (FIN_GPU=software FIN_REQUIRE_GPU=1, as CI's Linux job), and for the client gates the
# shells' system libraries (preview.yml's apt line). Network on a first run: the submodules, the npm
# packages, the fonts, the wasm-bindgen CLI, the pinned Codex, the client gates' tools.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
[ -z "${LAND_FAILURES_OUT:-}" ] || rm -f "$LAND_FAILURES_OUT"
die() { echo "land-check: $*" >&2; exit 1; }
# The machine is not fit for a check (too little disk, a missing tool): exit 75 (EX_TEMPFAIL), which
# land-runner reads as "not this branch": it requeues the batch and backs off instead of rejecting.
machine() { echo "land-check: $*" >&2; exit 75; }
fmt() { local s=$1; if [ "$s" -lt 60 ]; then echo "${s}s"; else printf '%dm%02ds' $((s / 60)) $((s % 60)); fi; }

# The tools every check needs, before anything runs: a missing one is the machine's fault (a
# runner started without the user's PATH), and the lane must see that it is not its branch (exit 75).
# The plan alone needs node and cargo. cargo-deny is skipped with FIN_SKIP_DENY=1, as the gates do;
# cargo-nextest only when LAND_RUST_RUNNER=nextest demands it (otherwise its absence falls back).
# The shell's own tests (LAND_CHECK_STEPS) check nothing unless LAND_CHECK_PREFLIGHT=1.
preflight() {
  local tools=(git node cargo) t missing=()
  if [ "${LAND_CHECK_PLAN:-0}" != 1 ]; then
    tools+=(rustc pnpm)
    [ "${FIN_SKIP_DENY:-0}" = 1 ] || tools+=(cargo-deny)
    [ "${LAND_RUST_RUNNER:-}" != nextest ] || tools+=(cargo-nextest)
  fi
  for t in "${tools[@]}"; do command -v "$t" >/dev/null 2>&1 || missing+=("$t"); done
  [ ${#missing[@]} -eq 0 ] && return 0
  for t in "${missing[@]}"; do
    echo "land-check: $t not found on PATH ($PATH): the queue machine's environment is broken, not this branch" >&2
  done
  exit 75   # as machine() does, after naming every missing tool
}
if [ -z "${LAND_CHECK_STEPS:-}" ] || [ "${LAND_CHECK_PREFLIGHT:-0}" = 1 ]; then preflight; fi

# A caller that names the merged commit (land-runner, land-presubmit-check) runs the check in a tree
# of its own: the submodule step may reset what is wrong there, never in a checkout by hand.
submodule_repair=${LAND_HEAD:+ --repair}
LAND_HEAD=${LAND_HEAD:-$(git rev-parse HEAD)}
if [ -z "${LAND_BASE:-}" ]; then
  # The newest merge base with any remote's copy of the target (remotes can lag behind each other).
  for ref in $(git for-each-ref --format='%(refname)' "refs/remotes/*/${LAND_TARGET:-sp4c-edit-breadth}"); do
    mb=$(git merge-base HEAD "$ref") || continue
    if [ -z "${LAND_BASE:-}" ] || git merge-base --is-ancestor "$LAND_BASE" "$mb"; then LAND_BASE=$mb; fi
  done
  [ -n "${LAND_BASE:-}" ] || die "LAND_BASE is not set and no remote has ${LAND_TARGET:-sp4c-edit-breadth}: set LAND_BASE=<rev>"
fi
export LAND_BASE LAND_HEAD
cache=${LAND_CACHE_DIR:-$HOME/.cache/fin-land}
checkout_key=$(pwd -P | git hash-object --stdin | cut -c1-12)
# shellcheck source=scripts/land-target-root.sh
. scripts/land-target-root.sh
export CARGO_TARGET_DIR=${LAND_CARGO_TARGET_DIR:-$(land_target_root)/land-check-$checkout_key}
# As CI's Linux job (.github/workflows/ci.yml matrix): GPU tests on lavapipe, failing rather than skipping.
export FIN_GPU=software FIN_REQUIRE_GPU=1 FIN_REQUIRE_PLATFORM_CODECS=0
# As GitHub Actions: CI=true (vitest's fresh-bins setup then builds nothing: the rust build step
# built every binary with the default members' features, as CI does; blessing is refused).
export CI=true
# The gate env (FIN_GATE_BASE/HEAD, FIN_SKEW_PIN_MAINLINE) goes on the gates step only, as ci.yml
# sets it: exported, it reached `pnpm test:gates`, whose skew-pin tests then judged their own fixture
# repositories as the mainline and failed. Not exported: the steps' `( eval … )` subshells see it.
# shellcheck disable=SC2034  # read by the gates step through eval (land-plan.mjs)
LAND_SKEW_PIN_MAINLINE=${LAND_ENTRIES:+1}
# No sccache (a RUSTC_WRAPPER, or a CC/CXX launcher, the user's shell may set): the server a check
# starts lives in land-runner's cgroup, so a runner restart kills it under every other build on the
# machine that shares it. The check's own target dir keeps its builds instead.
is_sccache() { case "$1" in sccache|sccache\ *|*/sccache|*/sccache\ *) return 0 ;; *) return 1 ;; esac; }
for v in RUSTC_WRAPPER CARGO_BUILD_RUSTC_WRAPPER $(compgen -e | grep -E '^(CC|CXX)(_[A-Za-z0-9_]+)?$'); do
  if is_sccache "${!v:-}"; then unset "$v"; fi
done
if [ "${LAND_RELEASE_INCREMENTAL:-0}" = 1 ]; then export CARGO_PROFILE_RELEASE_INCREMENTAL=true; fi
# The real-font tests read a warmed cache (FIN_REQUIRE_FONTS=1 on the Rust lines), one per catalog.
catalog_key=$(git hash-object crates/fin-fonts/catalog/catalog.json 2>/dev/null || echo none)
FIN_LAND_FONT_CACHE="$cache/font-cache/${catalog_key:0:16}"
export FIN_LAND_FONT_CACHE

echo "land-check: $(git rev-parse --short "$LAND_BASE")..$(git rev-parse --short "$LAND_HEAD"), CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
[ -n "${LAND_CHECK_STEPS:-}" ] || node scripts/land-plan.mjs
if [ "${LAND_CHECK_PLAN:-0}" = 1 ]; then exit 0; fi
# LAND_CHECK_STEPS=<file> runs that file's steps instead (the shell's own tests).
if [ -n "${LAND_CHECK_STEPS:-}" ]; then plan=$(cat "$LAND_CHECK_STEPS"); else plan=$(node scripts/land-plan.mjs --steps); fi

# ----------------------------------------------------------------------------- step functions ---
# Called from the plan's commands (they run in a subshell of this script).

# Warms the font cache once per catalog (fetches every catalog file and checks it). Each catalog's
# cache stays while it is used (its .ok is touched); one unused for 30 days goes.
# Two checks warming the same catalog: the first `mv` wins and the other drops its copy, so a warmed
# cache is never replaced while a test reads it. Leftover warm dirs older than a day go too.
land_font_cache() {
  local name old dir
  dir=$(dirname "$FIN_LAND_FONT_CACHE")
  mkdir -p "$dir"
  if [ ! -f "$FIN_LAND_FONT_CACHE.ok" ]; then
    # mktemp, not $$: the parallel steps are subshells of one shell and share its $$.
    local tmp
    tmp=$(mktemp -d "$FIN_LAND_FONT_CACHE.tmp.XXXXXX") || return 1
    cargo run -q --release -p fin-fonts --example warm_cache -- "$tmp" || { rm -rf "$tmp"; return 1; }
    # rename(2) onto a missing name is atomic and fails onto a filled one, where another check got
    # there first: keep its cache. node, not `mv`: macOS has no `mv -T`, and a check-then-mv races.
    node -e 'require("fs").renameSync(process.argv[1], process.argv[2])' "$tmp" "$FIN_LAND_FONT_CACHE" 2>/dev/null || rm -rf "$tmp"
    [ -d "$FIN_LAND_FONT_CACHE" ] || return 1
  fi
  touch "$FIN_LAND_FONT_CACHE.ok"
  name=$(basename "$FIN_LAND_FONT_CACHE")
  while IFS= read -r old; do
    [ "$(basename "$old" .ok)" = "$name" ] || rm -rf "${old%.ok}" "$old"
  done < <(find "$dir" -maxdepth 1 -name '*.ok' -mtime +30)
  find "$dir" -mindepth 1 -maxdepth 1 -type d -name '*.tmp.*' -mtime +1 -exec rm -rf {} +
  echo "font cache: $FIN_LAND_FONT_CACHE"
}

# The wasm-bindgen CLI of the locked version (scripts/build-wasm.mjs refuses any other), installed
# once under the cache dir; exported as WASM_BINDGEN for the build after it.
land_wasm_bindgen() {
  local ver root
  ver=$(node -e 'import("./scripts/build-wasm.mjs").then((m) => console.log(m.lockedVersion(".", "wasm-bindgen")))') || return
  [ -n "$ver" ] || return 1
  root="$cache/tools/wasm-bindgen-$ver"
  if [ ! -x "$root/bin/wasm-bindgen" ]; then
    cargo install -q wasm-bindgen-cli --version "=$ver" --locked --root "$root" || return
  fi
  export WASM_BINDGEN="$root/bin/wasm-bindgen"
}

# --------------------------------------------------------------------------------------- run ---
results=$(mktemp -d)
group_logs=() # the running group's step logs, until it prints them
# vitest's JSON report (the failed files its rerun runs); flaky tests of every rerun, in order.
export LAND_VITEST_JSON="$results/vitest-report.json"
t0=$(date +%s)
free_gb() { df -Pk "$1" | awk 'NR == 2 { print int($4 / 1048576) }'; }
finish() {
  local rc=$? f unfinished=""
  ! declare -F exclusive_off >/dev/null || exclusive_off
  # A step that started and wrote no summary line was killed (it, its group or the check): never a pass.
  for f in "$results"/*.name; do
    [ -f "$f" ] && [ ! -f "${f%.name}.line" ] && unfinished+="$(cat "$f")"$'\n'
  done
  if [ -n "$unfinished" ] && [ "$rc" = 0 ]; then rc=1; fi
  # A group cut short (the check was killed while it ran) never printed its steps' logs: print them.
  # ${a[@]+"${a[@]}"}: an empty array is unbound under set -u before bash 4.4 (macOS's /bin/bash 3.2).
  for f in ${group_logs[@]+"${group_logs[@]}"}; do echo; echo "=== land-check: cut short, the log so far:"; cat "$f" 2>/dev/null; done
  # What still failed, for land-runner's blame (before the closing lines, which are its mailed tail).
  if [ -n "${LAND_FAILURES_OUT:-}" ]; then
    node scripts/land-blame.mjs failures "$results" --rc "$rc" --vitest-report "$LAND_VITEST_JSON" --out "$LAND_FAILURES_OUT" ||
      echo "land-check: could not write the failure summary to $LAND_FAILURES_OUT" >&2
  fi
  echo
  echo "land-check summary ($(git rev-parse --short "$LAND_BASE")..$(git rev-parse --short "$LAND_HEAD")):"
  for f in "$results"/*.name; do
    [ -f "$f" ] || continue
    if [ -f "${f%.name}.line" ]; then echo "  $(cat "${f%.name}.line")"
    else printf '  %-22s FAILED: killed before it finished\n' "$(cat "$f")"; fi
  done
  # The disk the check left, beside the disk step's "free:" line at its start: the build growth that
  # LAND_BUILD_GROWTH_GB estimates.
  local left=""
  [ ! -d "${CARGO_TARGET_DIR:-}" ] || left=$(free_gb "$CARGO_TARGET_DIR" 2>/dev/null) || left=""
  [ -z "$left" ] || echo "land-check: free at the end: $left GB at the target dir"
  if [ "$rc" = 0 ]; then echo "land-check: passed in $(fmt $(( $(date +%s) - t0 )))"
  else echo "land-check: FAILED (exit $rc) after $(fmt $(( $(date +%s) - t0 )))"; fi
  if [ "$rc" = 75 ]; then
    local fault="" fid
    for fid in "$results"/*.rc; do
      if [ -f "$fid" ] && [ "$(cat "$fid")" = 75 ]; then fault+="$(cat "${fid%.rc}.name"), "; fi
    done
    echo "land-check: the machine is not fit for a check: ${fault%, } (exit 75: not this branch's fault; the batch is requeued)"
  fi
  # The closing blocks: the tests that failed (of the steps that failed), then the flaky ones. With
  # the summary above they fit the tail land-runner mails (its last 60 lines): at most 20 failed and
  # 10 flaky, fewer when the summary is long, each list pointing at the log for the rest.
  local id failed_list="$results/failed-tests" flaky_n=0 budget nfail cap fcap qlines="" qn=0
  : > "$failed_list"
  for f in "$results"/*.failed; do
    [ -f "$f" ] || continue
    id=$(basename "$f" .failed)
    [ "$(cat "$results/$id.rc" 2>/dev/null || echo 1)" = 0 ] || cat "$f" >> "$failed_list"
  done
  [ ! -s "$results/flaky" ] || flaky_n=$(grep -c . "$results/flaky" || true)
  # Known flakes (scripts/flaky-quarantine.json): named below, and in the merge queue's runner commented on
  # their issue (scripts/land-quarantine.mjs). It records only: the verdict is the reruns' alone.
  if [ "$flaky_n" -gt 0 ]; then qlines=$(node scripts/land-quarantine.mjs "$results/flaky") || qlines=""; fi
  [ -z "$qlines" ] || qn=$(grep -c . <<< "$qlines" || true)
  # Each started step is one summary line: count the files.
  set -- "$results"/*.name
  [ -e "$1" ] || set --
  budget=$(( 60 - $# - 4 ))   # the summary header, the free-at-end and verdict lines, one spare
  fcap=$(( flaky_n > 10 ? 10 : flaky_n ))
  nfail=$(grep -c . "$failed_list" || true)
  cap=$(( budget - (flaky_n > 0 ? fcap + 2 + qn : 0) - 2 ))
  [ "$cap" -le 20 ] || cap=20
  [ "$cap" -ge 1 ] || cap=1
  if [ "$nfail" -gt 0 ]; then
    echo "land-check: failed tests:"
    head -n "$cap" "$failed_list" | sed 's/^/  FAILED: /'
    if [ "$nfail" -gt "$cap" ]; then echo "  … and $((nfail - cap)) more: see the log"; fi
  fi
  if [ "$flaky_n" -gt 0 ]; then
    echo "land-check: flaky: these failed beside the other tests and passed when rerun alone:"
    head -n "$fcap" "$results/flaky" | sed 's/^/  FLAKY: /'
    if [ "$flaky_n" -gt "$fcap" ]; then echo "  … and $((flaky_n - fcap)) more: see the FLAKY blocks in the log"; fi
    [ -z "$qlines" ] || printf '%s\n' "$qlines"
  fi
  rm -rf "$results"
  exit "$rc"
}
trap finish EXIT
# A signal (land-runner's timeout or restart, a watchdog) fails the check. Untrapped, bash still runs
# the EXIT trap on SIGTERM but with $? = 0, so a killed check printed "passed" over a summary missing
# the killed steps. A step's subshell resets these traps: the signal ends it as before.
for sig in HUP INT TERM; do
  # shellcheck disable=SC2064 # each trap names its own signal
  trap "echo; echo 'land-check: killed by SIG$sig' >&2; exit $((128 + $(kill -l "$sig")))" "$sig"
done

n=0
# Runs one step and records its line in the summary; returns its exit status.
step() { # name command
  local name=$1 run=$2 start rc=0 took id=${STEP_ID:-}
  if [ -z "$id" ]; then n=$((n + 1)); id=$(printf '%03d' "$n"); fi
  echo
  echo "=== land-check: $name: $run"
  printf '%s\n' "$name" > "$results/$id.name"
  start=$(date +%s)
  # shellcheck disable=SC2030 # each step's own file, for its subshell only
  ( export LAND_FAILED_FILE="$results/$id.failed"; eval "$run" ) </dev/null || rc=$?
  took=$(fmt $(( $(date +%s) - start )))
  echo "$rc" > "$results/$id.rc"
  # The test-hooks addon is fresh: the test group's vitest must not rebuild it under the Rust tests.
  if [ "$name" = "fin-node build:test" ] && [ "$rc" = 0 ]; then : > "$results/addon-built"; fi
  if [ "$rc" != 0 ]; then
    printf '%-22s FAILED (exit %s) after %s' "$name" "$rc" "$took" > "$results/$id.line"
    echo "--- land-check: $name FAILED (exit $rc) after $took"
    return "$rc"
  fi
  printf '%-22s ok %s' "$name" "$took" > "$results/$id.line"
  echo "--- land-check: $name ok in $took"
}

# Steps that share a group run at the same time, each into its own log, printed when all ended.
group() { # name<TAB>command lines
  local name run i=0 pids=() logs=() rc=0 start
  start=$(date +%s)
  echo
  echo "=== land-check: at the same time: $(cut -f1 <<< "$1" | paste -sd, - | sed 's/,/, /g')"
  while IFS=$'\t' read -r name run _; do
    i=$((i + 1))
    logs+=("$results/group-$i.log")
    n=$((n + 1))
    # FIN_NODE_TEST_PREBUILT=1 (packages/fin-node/test/build.ts): vitest's setup would rewrite
    # packages/fin-node/test/native while fin's server tests beside it load that addon.
    {
      if [ -f "$results/addon-built" ]; then export FIN_NODE_TEST_PREBUILT=1; fi
      STEP_ID=$(printf '%03d' "$n") step "$name" "$run"
    } > "$results/group-$i.log" 2>&1 &
    pids+=($!)
  done <<< "$1"
  group_logs=(${logs[@]+"${logs[@]}"})
  for i in "${!pids[@]}"; do wait "${pids[$i]}" || rc=1; done
  for i in "${!logs[@]}"; do cat "${logs[$i]}"; done
  group_logs=()
  echo "--- land-check: the group took $(fmt $(( $(date +%s) - start )))"
  return "$rc"
}

disk() {
  local need=${LAND_MIN_FREE_GB:-25} max=${LAND_TARGET_MAX_GB:-60} dir=$CARGO_TARGET_DIR gb size
  mkdir -p "$dir" "$cache"
  size=$(du -sk "$dir" 2>/dev/null | awk '{ print int($1 / 1048576) }')
  if [ "${size:-0}" -gt "$max" ]; then
    echo "target dir: ${size} GB, over ${max} GB: removing its incremental caches"
    # <profile>/incremental and <triple>/<profile>/incremental
    find "$dir" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {} +
    size=$(du -sk "$dir" | awk '{ print int($1 / 1048576) }')
    if [ "$size" -gt "$max" ]; then
      echo "target dir: still ${size} GB: cargo clean (the next build is a cold one)"
      cargo clean -q || die "cargo clean of $dir failed: the machine needs its target dir cleaned by hand"
      # cargo clean removes the target dir itself: made again, so df below measures its filesystem.
      mkdir -p "$dir"
    fi
  fi
  for d in . "$dir"; do
    gb=$(free_gb "$d") && [[ $gb =~ ^[0-9]+$ ]] || machine "df could not measure the free space where $d is: the machine needs a look; the landing itself is not at fault"
    [ "$gb" -ge "$need" ] || machine "the machine has only ${gb} GB free where $d is (need $need): free space on it (old target dirs, archive/ scratch); the landing itself is not at fault"
  done
  # The skew builds run in <target>/client-gates after the check's other builds have grown the
  # target dir: their floor plus that growth, now, or a requeue (land-runner backs off and retries).
  if grep -q $'^client gates\t' <<< "$plan"; then
    # Unset: the skew builds' default; empty: 0, as their own Number() reads it. Decimal, never octal.
    local floor=${FIN_SKEW_MIN_FREE_GB-25} growth=${LAND_BUILD_GROWTH_GB:-20} cg
    floor=${floor:-0}
    [[ $floor =~ ^[0-9]{1,6}$ && $growth =~ ^[0-9]{1,6}$ ]] || machine "FIN_SKEW_MIN_FREE_GB ($floor) and LAND_BUILD_GROWTH_GB ($growth) must be whole GB (at most 6 digits): fix the host's settings"
    floor=$((10#$floor)) growth=$((10#$growth))
    cg=$(( floor + growth ))
    gb=$(free_gb "$dir") && [[ $gb =~ ^[0-9]+$ ]] || machine "df could not measure the free space where $dir is: the machine needs a look; the landing itself is not at fault"
    [ "$gb" -ge "$cg" ] || machine "the machine has only ${gb} GB free at the target dir, needed ${cg} for a check with client gates (the skew builds' ${floor} after the check's builds grow it by about ${growth}, LAND_BUILD_GROWTH_GB): free space on it (old target dirs, archive/ scratch); the landing itself is not at fault"
    [ "$cg" -le "$need" ] || need=$cg
  fi
  echo "free: $(free_gb .) GB here, $(free_gb "$dir") GB at the target dir (need $need); target dir ${size:-0} GB"
}
if [ "${LAND_CHECK_SKIP_SETUP:-0}" != 1 ]; then
  step "disk" disk
  # Each submodule at its pin with a clean tree, repaired where it is not (scripts/land-submodules.sh).
  step "submodules" "bash scripts/land-submodules.sh$submodule_repair"
  step "pnpm install" "pnpm install --frozen-lockfile --loglevel error"
  # Before any step, as the tools above: a machine that lacks one fails here (exit 75), not mid-run.
  # shellcheck disable=SC2016 # $cache expands in the step's eval
  if grep -q $'^client gates\t' <<< "$plan"; then step "client-gates tools" 'node scripts/land-client-gates.mjs tools --cache "$cache"'; fi
fi
# A list of failed binaries an earlier landing left (or a `run` that died before writing its own)
# is never rerun.
rm -f "$CARGO_TARGET_DIR/land-tests-failed.json"
# Every planned step runs even after one failed (unless LAND_CHECK_FAIL_FAST=1), so a rejection
# names every failure at once; the check fails at the end.
failed=0
# What the check exits with once a step failed: 75 when at least one did and every failed step
# exited 75 (the machine is not fit: land-runner requeues), else 1. A step killed by a signal (128+n)
# or one that never wrote its rc (killed with its group) is a failure of the check, never a 75.
failed_rc() {
  local f any=0 rc
  for f in "$results"/*.rc; do
    [ -f "$f" ] || continue
    rc=$(cat "$f")
    if [ "$rc" = 75 ]; then any=1; elif [ "$rc" != 0 ]; then echo 1; return; fi
  done
  for f in "$results"/*.name; do
    if [ -f "$f" ] && [ ! -f "${f%.name}.rc" ]; then echo 1; return; fi
  done
  if [ "$any" = 1 ]; then echo 75; else echo 1; fi
}
outcome() { if [ "$1" != 0 ]; then failed=1; [ "${LAND_CHECK_FAIL_FAST:-0}" != 1 ] || exit "$(failed_rc)"; fi; }
# Reruns a failed test step's failures once, alone (the header says why); returns its verdict.
rerun_step() { # id name rerun-command
  local id=$1 name=$2 run=$3 rc=0 start took first names count
  first=$(cat "$results/$id.rc")
  echo
  echo "=== land-check: $name: rerun of what failed, alone: $run"
  start=$(date +%s)
  : > "$results/$id.flaky"
  # shellcheck disable=SC2031 # each step's own file, for its subshell only
  ( export LAND_FLAKY_FILE="$results/$id.flaky" LAND_FAILED_FILE="$results/$id.failed"; eval "$run" ) </dev/null || rc=$?
  took=$(fmt $(( $(date +%s) - start )))
  if [ "$rc" = 0 ]; then
    count=$(grep -c . "$results/$id.flaky" || true)
    names=$(head -n 3 "$results/$id.flaky" | paste -sd';' - | sed 's/;/; /g')
    [ "$count" -le 3 ] || names="$names; … $((count - 3)) more"
    printf '%-22s ok (%s failed then passed on rerun: %s)' "$name" "$count" "$names" > "$results/$id.line"
    cat "$results/$id.flaky" >> "$results/flaky"
    echo 0 > "$results/$id.rc"
    echo "--- land-check: $name passed on its rerun in $took; flaky: $names"
    return 0
  fi
  # What passed on the rerun is still named, though the step fails on the rest.
  cat "$results/$id.flaky" >> "$results/flaky"
  printf '%-22s FAILED (exit %s), and again on its rerun' "$name" "$first" > "$results/$id.line"
  echo "--- land-check: $name FAILED again on its rerun after $took"
  return 1
}

# The tests group holds the host (land-runner only): while it runs, LAND_TESTS_ACTIVE_FILE holds this
# check's PID, and `heavy` on this host holds back lane builds that are not part of this check (dotfiles' heavy,
# HEAVY_EXCLUSIVE_FILE). Written atomically, removed when the group ends and on every exit (finish).
exclusive_on() {
  # Only land-runner's own check (LAND_ENTRIES, no LAND_PRESUBMIT_RESULT): a lane's presubmit never holds the host,
  # even if land.env exported the variable to it.
  [ -n "${LAND_TESTS_ACTIVE_FILE:-}" ] && [ -n "${LAND_ENTRIES:-}" ] && [ -z "${LAND_PRESUBMIT_RESULT:-}" ] &&
    [ "$1" = "${LAND_EXCLUSIVE_GROUP:-tests}" ] || return 0
  # Another live check's marker (one code runner per host is the setup; a second one must not lift the
  # first one's hold when it ends): left as it is.
  local held; held=$(head -n 1 "$LAND_TESTS_ACTIVE_FILE" 2>/dev/null) || held=""
  if [[ $held =~ ^[1-9][0-9]*$ ]] && [ "$held" != "$$" ] && kill -0 "$held" 2>/dev/null; then
    echo "land-check: another check (pid $held) holds the tests-group marker $LAND_TESTS_ACTIVE_FILE: left to it" >&2
    return 0
  fi
  mkdir -p "$(dirname "$LAND_TESTS_ACTIVE_FILE")" 2>/dev/null &&
    printf '%s\n' "$$" > "$LAND_TESTS_ACTIVE_FILE.$$" && mv -f "$LAND_TESTS_ACTIVE_FILE.$$" "$LAND_TESTS_ACTIVE_FILE" ||
    echo "land-check: could not write the tests-group marker $LAND_TESTS_ACTIVE_FILE (lane builds are not held back)" >&2
}
exclusive_off() { # only our own marker: another runner's check on this host may hold the file
  [ -n "${LAND_TESTS_ACTIVE_FILE:-}" ] || return 0
  rm -f "$LAND_TESTS_ACTIVE_FILE.$$" 2>/dev/null
  [ "$(head -n 1 "$LAND_TESTS_ACTIVE_FILE" 2>/dev/null)" != "$$" ] || rm -f "$LAND_TESTS_ACTIVE_FILE"
}
pending="" pending_group=""
flush() {
  [ -n "$pending" ] || return 0
  local rc=0 first=$n name run rerun i=0 id
  exclusive_on "$pending_group"
  if [ "$(wc -l <<< "$pending")" -gt 1 ] && [ "${LAND_CHECK_SERIAL:-0}" != 1 ]; then group "$pending" || rc=$?
  else
    local r
    while IFS=$'\t' read -r name run _; do r=0; step "$name" "$run" || r=$?; [ "$r" = 0 ] || rc=$r; done <<< "$pending"
  fi
  # After the whole group, and serially: each failed test step's failures once more.
  if [ "$rc" != 0 ] && [ "${LAND_CHECK_NO_RERUN:-0}" != 1 ]; then
    rc=0
    while IFS=$'\t' read -r name run rerun; do
      i=$((i + 1)); id=$(printf '%03d' $((first + i)))
      [ "$(cat "$results/$id.rc")" != 0 ] || continue
      # A machine fault (exit 75) is not a flake: no rerun, the step stays failed with its 75.
      if [ "$(cat "$results/$id.rc")" = 75 ]; then rc=1; continue; fi
      if [ -z "$rerun" ] || [ "$rerun" = "-" ] || ! rerun_step "$id" "$name" "$rerun"; then rc=1; fi
    done <<< "$pending"
  fi
  pending="" pending_group=""
  exclusive_off
  outcome "$rc"
}
while IFS=$'\t' read -r name grp run rerun; do
  [ -n "$name" ] || continue
  entry="$name"$'\t'"$run"$'\t'"${rerun:--}"
  if [ "$grp" != "-" ] && [ "$grp" = "$pending_group" ]; then pending+=$'\n'"$entry"; continue; fi
  flush
  if [ "$grp" != "-" ]; then pending=$entry pending_group=$grp; continue; fi
  # A step outside a group runs alone already; a test step there still gets its rerun.
  pending=$entry pending_group=""
  flush
done <<< "$plan"
flush
# The check never changes tracked files (land-runner refuses a landing whose check did).
tree_clean() {
  local changed; changed=$(git status --porcelain --untracked-files=no)
  [ -z "$changed" ] || { echo "tracked files changed:"; echo "$changed"; return 1; }
}
rc=0; step "tree clean" tree_clean || rc=$?
outcome "$rc"
[ "$failed" = 0 ] || exit "$(failed_rc)"
