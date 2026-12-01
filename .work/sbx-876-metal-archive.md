# sbx-876-metal-archive

Goal: #876 (7C Task 21) Finisher-owned read-only Metal shader archive for confined media workers; drop dirhelper and the user's Metal caches from the macOS worker profile.

## Status
- Implemented, reviewed twice (codex_o); review findings fixed except the owner question below.
- Spec 7 §25.3/§25.4 and READY comment updated with evidence.

## Next step
- land submit --lane a --task 876 once `land` is fixed (or --skip-check is approved).
- land submit --lane a --task 876; land wait; wt-done; post evidence on #189.

## Blockers/questions
- `land` (modified 2026-12-01 11:57) dies on macOS, line 450 `PH_WRAP[*]: unbound variable`: land-presubmit-check.sh takes the heavy slot itself, PH_WRAP=(), bash 3.2 + set -u. Fix `${PH_WRAP[*]-}`; owner's tool. --skip-check was denied by auto mode.

## Last verification
- fin-sandbox 177/177; sandbox:suite worker 21 denied/0 uncontrolled; fin-workers macOS 18/18; finisherd 77 files 1163 passed; shader-cache TS 33 (+1 skip)
- e2e look/proxy/preview/listen/layers/reel/sandbox pass (render: #1039, pre-existing)
- cold look p50/p95 archive 96/100, unconfined 82/87, none 1336/1351 ms (load ~3.5, CPU idle); #810 scrub p95 89.0/90.1/87.4 ms
