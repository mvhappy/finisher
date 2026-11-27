#!/usr/bin/env bash
# The merge queue's check (land-runner runs it in its clone at the merged commit, as
# `bash -e -o pipefail scripts/land-check.sh`): the gates, the golden-schema check, and the cargo,
# wasm and vitest tests of what the range touches and its dependents (scripts/land-plan.mjs says
# which and why). It never commits, checks out or edits tracked files.
#
# Inputs (exported by land-runner): LAND_BASE (the target before), LAND_HEAD (the merged commit,
# HEAD), LAND_CHANGED_FILES (a file listing `git diff --name-only base head`). By hand, in any
# checkout: LAND_BASE defaults to the merge base of HEAD and the first remote's copy of LAND_TARGET
# (default sp4c-edit-breadth), LAND_HEAD to HEAD, the changed files to that diff:
#   LAND_CHECK_PLAN=1 bash scripts/land-check.sh               # print the plan and exit
#   LAND_BASE=<rev> bash scripts/land-check.sh                 # run it
# Settings: LAND_CARGO_TARGET_DIR (default ~/.cache/fin-targets/land-check: kept between landings,
# so builds are incremental; one per checkout, never shared), LAND_CACHE_DIR (default
# ~/.cache/fin-land: the warmed font cache, keyed by the font catalog, and the wasm-bindgen CLI of
# the locked version), LAND_MIN_FREE_GB (default 25: fail early below it), LAND_CHECK_FAIL_FAST=1
# (stop at the first failing step; by default every step runs and the check fails at the end).
# Needs Node and pnpm, the Rust toolchain, cmake and nasm, cargo-deny and, for the GPU tests,
# lavapipe (FIN_GPU=software FIN_REQUIRE_GPU=1, as CI's Linux job). Network on a first run: the
# submodules, the npm packages, the fonts, the wasm-bindgen CLI, the pinned Codex.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
die() { echo "land-check: $*" >&2; exit 1; }
fmt() { local s=$1; if [ "$s" -lt 60 ]; then echo "${s}s"; else printf '%dm%02ds' $((s / 60)) $((s % 60)); fi; }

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
export CARGO_TARGET_DIR=${LAND_CARGO_TARGET_DIR:-$HOME/.cache/fin-targets/land-check}
# As CI's Linux job (.github/workflows/ci.yml matrix): GPU tests on lavapipe, failing rather than skipping.
export FIN_GPU=software FIN_REQUIRE_GPU=1 FIN_REQUIRE_PLATFORM_CODECS=0
# The real-font tests read a warmed cache (FIN_REQUIRE_FONTS=1 on the Rust lines), one per catalog.
FIN_LAND_FONT_CACHE="$cache/font-cache/$(git hash-object crates/fin-fonts/catalog/catalog.json | cut -c1-16)"
export FIN_LAND_FONT_CACHE

echo "land-check: $(git rev-parse --short "$LAND_BASE")..$(git rev-parse --short "$LAND_HEAD"), CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
node scripts/land-plan.mjs
if [ "${LAND_CHECK_PLAN:-0}" = 1 ]; then exit 0; fi
plan=$(node scripts/land-plan.mjs --steps)

# ----------------------------------------------------------------------------- step functions ---
# Called from the plan's commands (they run in a subshell of this script).

# Warms the font cache once per catalog (fetches every catalog file and checks it); older ones go.
land_font_cache() {
  if [ -f "$FIN_LAND_FONT_CACHE.ok" ]; then echo "font cache: $FIN_LAND_FONT_CACHE"; return 0; fi
  local tmp="$FIN_LAND_FONT_CACHE.tmp.$$"
  rm -rf "$tmp"
  cargo run -q --release -p fin-fonts --example warm_cache -- "$tmp" || { rm -rf "$tmp"; return 1; }
  find "$cache/font-cache" -mindepth 1 -maxdepth 1 ! -name "$(basename "$tmp")" -exec rm -rf {} +
  mv "$tmp" "$FIN_LAND_FONT_CACHE" && touch "$FIN_LAND_FONT_CACHE.ok"
}

# The wasm-bindgen CLI of the locked version (scripts/build-wasm.mjs refuses any other), installed
# once under the cache dir; exported as WASM_BINDGEN for the build after it.
land_wasm_bindgen() {
  local ver root
  ver=$(node -e 'import("./scripts/build-wasm.mjs").then((m) => console.log(m.lockedVersion(".", "wasm-bindgen")))')
  root="$cache/tools/wasm-bindgen-$ver"
  if [ ! -x "$root/bin/wasm-bindgen" ]; then
    cargo install -q wasm-bindgen-cli --version "=$ver" --locked --root "$root"
  fi
  export WASM_BINDGEN="$root/bin/wasm-bindgen"
}

# --------------------------------------------------------------------------------------- run ---
summary=()
t0=$(date +%s)
finish() {
  local rc=$? line
  echo
  echo "land-check summary ($(git rev-parse --short "$LAND_BASE")..$(git rev-parse --short "$LAND_HEAD")):"
  for line in "${summary[@]}"; do echo "  $line"; done
  if [ "$rc" = 0 ]; then echo "land-check: passed in $(fmt $(( $(date +%s) - t0 )))"
  else echo "land-check: FAILED (exit $rc) after $(fmt $(( $(date +%s) - t0 )))"; fi
}
trap finish EXIT

step() { # name command
  local name=$1 run=$2 start rc=0
  echo
  echo "=== land-check: $name: $run"
  start=$(date +%s)
  ( eval "$run" ) </dev/null || rc=$?
  local took; took=$(fmt $(( $(date +%s) - start )))
  if [ "$rc" != 0 ]; then
    summary+=("$(printf '%-22s FAILED (exit %s) after %s' "$name" "$rc" "$took")")
    echo "--- land-check: $name FAILED (exit $rc) after $took"
    return "$rc"
  fi
  summary+=("$(printf '%-22s ok %s' "$name" "$took")")
  echo "--- land-check: $name ok in $took"
}

free_gb() { df -Pk "$1" | awk 'NR == 2 { print int($4 / 1048576) }'; }
disk() {
  local need=${LAND_MIN_FREE_GB:-25} dir=$CARGO_TARGET_DIR gb
  mkdir -p "$dir" "$cache"
  for d in . "$dir"; do
    gb=$(free_gb "$d")
    [ "$gb" -ge "$need" ] || die "only ${gb} GB free where $d is (need $need): clean up first (old target dirs, archive/ scratch)"
  done
  echo "free: $(free_gb .) GB here, $(free_gb "$dir") GB at the target dir"
}
step "disk" disk
step "submodules" "git submodule update --init --recommend-shallow --jobs 4"
step "pnpm install" "pnpm install --frozen-lockfile --loglevel error"
# Every planned step runs even after one failed (unless LAND_CHECK_FAIL_FAST=1), so a rejection
# names every failure at once; the check fails at the end.
failed=0
while IFS=$'\t' read -r name run; do
  [ -n "$name" ] || continue
  if ! step "$name" "$run"; then
    failed=1
    [ "${LAND_CHECK_FAIL_FAST:-0}" != 1 ] || exit 1
  fi
done <<< "$plan"
[ "$failed" = 0 ] || exit 1
