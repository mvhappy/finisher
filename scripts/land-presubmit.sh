#!/usr/bin/env bash
# land submit's presubmit: the land client runs it (`bash scripts/land-presubmit.sh`) on the branch
# merged with the target, in a temp worktree that has this checkout's node_modules, and refuses to
# queue the branch when it fails. Only the light read-only gates (gates.mjs --fast: no cargo, tsc
# or vitest), so a red file-size or commit-message check stops at the submitter instead of costing
# a queue cycle. The full check is land-check.sh's, in the runner.
set -euo pipefail
cd "$(dirname "$0")/.."
exec node scripts/gates.mjs --fast
