#!/usr/bin/env bash
# land submit's slow phase: the land client runs it after a green land-presubmit.sh, in the same
# temp worktree of the branch merged with the target, with its own timeout (LAND_CHECK_TIMEOUT).
# For a code range it runs the merge queue's own check, land-check.sh, so a red test stops at the
# submitter instead of costing a queue cycle; a docs-only range (land-runner's rule: land-plan.mjs
# --class) gets the fast gates alone. A green check writes `Check: land-check green at <merged
# commit> (branch <commit> on <target>)` to LAND_PRESUBMIT_RESULT (land copies it into the entry's
# metadata), a docs-only range `Check: not needed: a docs-only range`; with
# LAND_PRESUBMIT_SKIP_CHECK=1 (an older land's --skip-check) it writes `Check: skipped by
# <submitter> at <UTC time>` and runs nothing.
# Inputs, from land: LAND_BASE (the target), LAND_HEAD (the merged commit), LAND_BRANCH,
# LAND_SOURCE_TREE (the submitting checkout), LAND_SUBMITTER, and the host's presubmit.env
# (CARGO_BUILD_JOBS, the nice level, any land-check.sh setting, LAND_PRESUBMIT_TARGET_ROOT).
# Builds: in a warm target dir per host, $LAND_PRESUBMIT_TARGET_ROOT/presubmit-warm-v2 (root
# ~/.cache/fin-targets), reused by every presubmit, red or green, so a check builds only what the
# fresh temp tree makes cargo see as changed (its workspace crates; the dependencies stay built),
# as land-runner's one target dir does. It is capped by land-check.sh's own rule at
# LAND_PRESUBMIT_TARGET_MAX_GB (default 40): above it the incremental caches go, then the whole dir.
# It is never shared by two checks at once: the check re-runs itself under the host's heavy lock
# (dotfiles' `heavy`, which runs it at once when an ancestor holds the lock and takes it when a
# HEAVY_HELD is stale), and refuses to build without `heavy`. So heavy's limits apply: the
# presubmit.env HEAVY_CPU_QUOTA and HEAVY_MEMORY_MAX (300%, 8G by default; a caller's own
# systemd-run scope, e.g. LAND_PRESUBMIT_WRAP, stands instead), at the higher of HEAVY_NICE (15) and
# LAND_PRESUBMIT_NICE.
# The lock is the script's, not the caller's, because the warm dir is: a hand run, an older land or a
# host without LAND_PRESUBMIT_WRAP cannot share it unlocked. The wait counts against
# LAND_CHECK_TIMEOUT. The per-branch presubmit-<branch>-<hash> dirs of before go once idle for 6 hours.
# Cargo judges freshness by mtime, and land makes the next temp tree before its check gets the lock,
# so the check before may build after this tree's checkout: with the lock held, the tree's files are
# touched, newer than anything in the warm dir. heavy may run two checks at once (two slots), so a warm
# dir is also held for the whole check by a flock of its own: the first free of presubmit-warm-v2,
# presubmit-warm-v2-2 .. -N (new names: an older merged tree runs the older script, which builds in
# presubmit-warm without this lock or the stamp; that dir is left for the operator to remove by
# hand while the queue is idle, and counts toward the cap until then), where N is heavy's HEAVY_SLOTS (heavy.env, default 1), or
# LAND_PRESUBMIT_WARM_DIRS when that is lower; all busy: a wait for the first. Each extra dir is made
# on first use and costs a full warm target (tens of GB); the cap (LAND_PRESUBMIT_TARGET_MAX_GB) is a
# soft one for all of them together, estimated before the build: this check's dir gets what the
# others hold less. Otherwise one check could build a crate between
# another's touch and its build, and the other would take it as fresh: cargo's fingerprints name a
# path crate's files relative to its package root, and its unit hash has no tree path.
# No touch in land's kept tree (LAND_PRESUBMIT_TREE=persistent, dotfiles' LAND_PRESUBMIT_PERSISTENT):
# git checkout gives only the files that changed new times. That is safe only when this tree built the
# dir last and completely, so the dir's stamp (.land-presubmit-tree) names the tree, is cleared when a
# check starts and is written when land-check passes: any other tree's build, or a check that stopped
# part way (red, timed out, killed), forces the touch. Without that land (an older one, or the
# setting off), LAND_PRESUBMIT_TREE is unset and every check touches as before. For the same reason never the submitter's
# CARGO_TARGET_DIR: the merged tree's build there would pass for the checkout's own (AGENTS.md: one
# target dir per worktree). The node_modules land linked from the submitting checkout resolve
# workspace packages to that checkout's copies: they are replaced by a real install (land-check's
# own pnpm install, hard links from the store). The submodules come from the submitting checkout's
# clones when it has them in full (--reference). Linux only, as CI's Linux job whose GPU settings it uses.
# The line below tells land (dotfiles, read and never run) not to wrap this script in heavy: it takes the
# host's heavy lock itself (land's LAND_HEAVY), only for a code range's land-check, and a range that
# builds nothing (docs only, --skip-check, not Linux) writes heavy's grant line to HEAVY_GRANT_FILE
# itself, so land's limit starts then and the check never waits for a slot it does not use. An older
# land wraps it whole, as before.
# land-presubmit-wrap: self
set -euo pipefail
cd "$(dirname "$0")/.."
# No slot needed: the grant line heavy would write, so land's limit (counted from a grant) starts now.
no_slot() { if [ -n "${HEAVY_GRANT_FILE:-}" ]; then printf 'granted %s waited 0\n' "$(date +%s)" >> "$HEAVY_GRANT_FILE"; fi; }
: "${LAND_BASE:?set LAND_BASE to the target commit (land submit sets it)}"
head=${LAND_HEAD:-$(git rev-parse HEAD)}
now() { date -u +%Y-%m-%dT%H:%M:%SZ; }
record() { if [ -n "${LAND_PRESUBMIT_RESULT:-}" ]; then printf 'Check: %s\n' "$1" >> "$LAND_PRESUBMIT_RESULT"; fi; }
# An older land runs this script for --skip-check too (a current one records the skip itself).
if [ "${LAND_PRESUBMIT_SKIP_CHECK:-0}" = 1 ]; then
  no_slot
  record "skipped by ${LAND_SUBMITTER:-$(id -un)} at $(now)"
  echo "land-presubmit-check: --skip-check: land-check not run"
  exit 0
fi
# As land-runner: a plan that fails is code. A docs-only range records that, so the runner, which
# classifies the branch's own range, does not take it for an unchecked code entry.
class=$(node scripts/land-plan.mjs --class --base "$LAND_BASE" --head "$head") || class=code
if [ "$class" = docs ]; then
  no_slot
  record "not needed: a docs-only range"
  echo "land-presubmit-check: a docs-only range: no land-check"; exit 0
fi
if [ "$(uname -s)" != Linux ]; then
  no_slot
  echo "land-presubmit-check: land-check runs on Linux only (lavapipe, as CI's Linux job): not run here"; exit 0
fi
max_gb=${LAND_PRESUBMIT_TARGET_MAX_GB:-40}
[[ $max_gb =~ ^[0-9]+$ ]] || { echo "land-presubmit-check: LAND_PRESUBMIT_TARGET_MAX_GB=$max_gb: use a whole number of GB" >&2; exit 2; }
max_gb=$((10#$max_gb))
# The warm target dir is the host's one: only under the heavy lock (see above). Always through heavy,
# which checks an inherited HEAVY_HELD; LAND_PRESUBMIT_LOCKED marks the re-run. The heavy is land's
# LAND_HEAVY when set (the wrapper whose grant support land checked, so its grant line is the one land
# waits for), never another copy on PATH; else the one on PATH.
if [ "${LAND_PRESUBMIT_LOCKED:-}" != "$$" ]; then
  hv=${LAND_HEAVY:-heavy}
  if ! command -v "$hv" >/dev/null 2>&1; then
    if [ -n "${LAND_HEAVY:-}" ]; then what="LAND_HEAVY=$LAND_HEAVY is not an executable heavy"; else what="no heavy on PATH"; fi
    echo "land-presubmit-check: $what: the host's warm target dir is used only under its heavy lock (install dotfiles' heavy)" >&2; exit 2
  fi
  echo "land-presubmit-check: taking the host's heavy lock (heavy waits while another heavy build holds it)"
  LAND_PRESUBMIT_LOCKED=$$ exec "$hv" bash scripts/land-presubmit-check.sh
fi

src=${LAND_SOURCE_TREE:-}
src_git=$( [ -n "$src" ] && git -C "$src" rev-parse --absolute-git-dir 2>/dev/null || true)
while read -r _ path; do
  ref=()
  # git refuses a shallow reference repository (a --depth clone): that one is fetched instead.
  if [ -n "$src_git" ] && gd=$(git -C "$src/$path" rev-parse --absolute-git-dir 2>/dev/null) && [ "$gd" != "$src_git" ] &&
      [ "$(git -C "$src/$path" rev-parse --is-shallow-repository 2>/dev/null)" = false ]; then
    ref=(--reference "$gd")
  fi
  # protocol.file.allow: a host may point the submodules at local mirrors (file:// URLs in its git
  # config), which git refuses for submodules by default. The URLs are the submitter's own config and
  # this tree, so local transport is allowed here (land-check's own submodule step then finds them done).
  # A failure here is not final: land-submodules.sh fetches a pin update could not and fails, named,
  # on what it cannot repair.
  git -c protocol.file.allow=always submodule update -q --init --recommend-shallow ${ref[@]+"${ref[@]}"} -- "$path" </dev/null ||
    echo "land-presubmit-check: git submodule update of $path failed: checking it"
done < <(git config -f .gitmodules --get-regexp '^submodule\..*\.path$' || true)
# Each submodule at its pin with a clean index and work tree, repaired where it is not (a temp tree).
bash scripts/land-submodules.sh --verify --repair
# The linked node_modules go (only the links): land-check's install makes this tree's own.
while IFS= read -r f; do
  d=$(dirname "$f")
  if [ -L "$d/node_modules" ]; then rm "$d/node_modules"; fi
done < <(git ls-files -- package.json '*/package.json')

# shellcheck source=scripts/land-target-root.sh
. scripts/land-target-root.sh
root=$(land_target_root)
# The warm dir's lock is on fd 6 (heavy's slot lock is on 9, land's kept tree's on 8), and land-check's
# processes run without it, so a server one leaks cannot hold the dir.
# heavy exports HEAVY_SLOTS from heavy.env (it accepts any digits, 02 too); 1 when unset or not a count.
dirs=1
if [[ ${HEAVY_SLOTS:-} =~ ^[0-9]+$ ]] && [ $((10#$HEAVY_SLOTS)) -ge 1 ]; then dirs=$((10#$HEAVY_SLOTS)); fi
if [ -n "${LAND_PRESUBMIT_WARM_DIRS:-}" ]; then
  [[ $LAND_PRESUBMIT_WARM_DIRS =~ ^[0-9]+$ ]] && [ $((10#$LAND_PRESUBMIT_WARM_DIRS)) -ge 1 ] ||
    { echo "land-presubmit-check: LAND_PRESUBMIT_WARM_DIRS=$LAND_PRESUBMIT_WARM_DIRS: use a whole number, at least 1" >&2; exit 2; }
  [ $((10#$LAND_PRESUBMIT_WARM_DIRS)) -ge "$dirs" ] || dirs=$((10#$LAND_PRESUBMIT_WARM_DIRS))
fi
mkdir -p "$root"
lock() { # fd [-n]: an exclusive flock on the fd (flock(1), or perl's on the same fd on macOS)
  if command -v flock >/dev/null 2>&1; then flock ${2:+"$2"} "$1"; return; fi
  perl -MFcntl=:flock -e 'open(my $f, ">>&=", $ARGV[0]) or exit 2; flock($f, LOCK_EX | ($ARGV[1] ? LOCK_NB : 0)) or exit 1' "$1" "${2:+1}"
}
target_dir=""
for i in $(seq "$dirs"); do
  d=$root/presubmit-warm-v2; [ "$i" = 1 ] || d=$d-$i
  exec 6>> "$d.lock"
  if lock 6 -n; then target_dir=$d; break; fi
  exec 6>&-
done
if [ -z "$target_dir" ]; then
  target_dir=$root/presubmit-warm-v2
  echo "land-presubmit-check: every warm dir is in use: waiting for $target_dir"
  exec 6>> "$target_dir.lock"; lock 6
fi
mkdir -p "$target_dir"; touch "$target_dir"
# A soft cap for every warm dir together, estimated before the build: this one may use what the
# others hold now (in KiB; one du fails: counted as 0, with a warning). The older script's
# presubmit-warm counts too: it is real disk until the operator removes it.
others_k=0
for d in "$root"/presubmit-warm "$root"/presubmit-warm-v2*; do
  [ -d "$d" ] && [ "$d" != "$target_dir" ] || continue
  k=$(du -sk "$d" 2>/dev/null | awk 'NR == 1 { print $1 }') || k=""
  if [[ $k =~ ^[0-9]+$ ]]; then others_k=$(( others_k + 10#$k )); else echo "land-presubmit-check: warning: cannot size $d: counted as 0"; fi
done
dir_max=$(( (max_gb * 1048576 - others_k) / 1048576 )); [ "$dir_max" -ge 0 ] || dir_max=0
others=$(( others_k / 1048576 ))
# The per-branch dirs of before: once idle for 6 hours (an older script's check may still build in one).
find "$root" -mindepth 1 -maxdepth 1 -type d -name 'presubmit-*-[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]' -mmin +360 -exec rm -rf {} + \
  || echo "land-presubmit-check: warning: removing old per-branch warm dirs failed (another check may be removing them too)" >&2
# Newer than the warm dir's last build (see above), the submodules' files too; not node_modules.
# Not in land's kept tree when it built this dir last and completely (see above).
tree=$(pwd -P); stamp=$target_dir/.land-presubmit-tree
last=$(cat "$stamp" 2>/dev/null || true); rm -f "$stamp"
if [ "${LAND_PRESUBMIT_TREE:-}" = persistent ] && [ "$last" = "$tree" ]; then
  echo "land-presubmit-check: land's kept tree built $target_dir last: only the files git changed are new (no touch)"
else
  find . -mindepth 1 \( -name .git -o -name node_modules \) -prune -o -type f -exec touch -c -- {} +
fi
failures=$(mktemp "${TMPDIR:-/tmp}/land-presubmit-failures.XXXXXX")
trap 'rm -f "$failures"' EXIT
echo "land-presubmit-check: land-check.sh on $(git rev-parse --short "$LAND_BASE")..$(git rev-parse --short "$head"), CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-all}, nice $(ps -o nice= -p $$ | tr -d ' '), target dir $target_dir (cap ${dir_max} GB: ${max_gb} for every warm dir, ${others} GB in the others)"
rc=0
# Scope diff (land-check.sh's header): the gates and lints of what the range selects; the merge queue's
# own check, which never sets it, runs them all.
LAND_CHECK_SCOPE=diff LAND_HEAD=$head LAND_CARGO_TARGET_DIR=$target_dir LAND_TARGET_MAX_GB=$dir_max LAND_FAILURES_OUT=$failures \
  bash -e -o pipefail scripts/land-check.sh 6>&- || rc=$?
if [ "$rc" = 0 ]; then
  # Stamped only when land-check ran its steps: its end writes the failure summary (removed at its
  # start, before a LAND_CHECK_PLAN=1 exit), so a plan-only run or one that skipped its end leaves none.
  if [ "${LAND_PRESUBMIT_TREE:-}" = persistent ] && [ "${LAND_CHECK_PLAN:-0}" != 1 ] && [ -e "$failures" ]; then
    printf '%s\n' "$tree" > "$stamp"
  fi
  # The merged commit is local to the submitter's temp tree: name the branch commit and the target too.
  branch_commit=$(git rev-parse -q --verify "$head^2" >/dev/null && git rev-parse "$head^1" || echo "$head")
  record "land-check green at $head (branch $branch_commit on $(git rev-parse "$LAND_BASE"))"
  exit 0
fi
# What failed, last (land prints the end of this output).
# shellcheck disable=SC2016 # node code
if [ -s "$failures" ]; then
  node -e 'const f = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
const l = (k, xs) => { if (xs && xs.length) console.log(`  ${k}: ${xs.join(", ")}`); };
console.log("land-presubmit-check: land-check failed:");
l("steps", f.steps); l("Rust crates", f.rustCrates); l("vitest files", f.vitestFiles);
if (f.other) console.log("  and a failure no test names (see the steps above)");' "$failures" || true
fi
exit "$rc"
