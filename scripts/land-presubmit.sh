#!/usr/bin/env bash
# land submit's presubmit: the land client runs it (`bash scripts/land-presubmit.sh`) on the branch
# merged with the target, in a temp worktree that has this checkout's node_modules, and refuses to
# queue the branch when it fails. Only the light read-only gates (gates.mjs --fast: no cargo, tsc
# or vitest), so a red file-size or commit-message check stops at the submitter instead of costing
# a queue cycle. The slow phase, land-check.sh for a code range, is land-presubmit-check.sh's.
# LAND_BASE (the target's commit) and LAND_HEAD (the merged commit), set by land, give the range
# checks (commit messages, error ledger, SDK surface) the runner's range; by hand they fall back to
# the fetched integration branch.
# The line below tells land (dotfiles, read and never run) to run this phase without the heavy wrapper:
# read-only gates, no build, so a submit never waits for a heavy slot here.
# land-presubmit-wrap: none
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -n "${LAND_BASE:-}" ]; then export FIN_GATE_BASE=$LAND_BASE FIN_GATE_HEAD=${LAND_HEAD:-HEAD}; fi
exec node scripts/gates.mjs --fast
