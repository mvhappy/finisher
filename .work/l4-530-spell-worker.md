# l4-530-spell-worker (#530)

## Goal
Run the path rules' request-path resolution in the path worker with its deadline, no probe-then-walk
split, per-mount stuck set, no head-of-line blocking; folded-in sync calls off the loop.

## Status
- Done this round: mountOf B1/B2; F1 rule files per decision; F2 project remember read/write; nits.
- Done before: placeAgent (Codex isolation checks off the loop, f10ec8510), verified on agent-codex*
  with fake-codex (full config; failures only ENGINE_BUSY sweepMattes).
- Open: coordinator re-check of this round.
- Open (residual, spec): person actions (rules list/localize/remove, trust adoption, saved prompts)
  still read/write project files on the loop.

## Next step
Report head SHA and outcomes to the coordinator.

## Blockers/questions
None.

## Last verification
tsc clean; path-worker*, mounts, spell, overlap, trust/remember/rules, codex probe suites pass
(fast config; failures only ENGINE_BUSY sweepMattes, the other lane's).
