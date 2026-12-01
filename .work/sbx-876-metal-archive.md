# sbx-876-metal-archive

Goal: #876 (7C Task 21) Finisher-owned read-only Metal shader archive for confined media workers; drop dirhelper and the user's Metal caches from the macOS worker profile.

## Status
- Implemented, reviewed twice (codex_o); review findings fixed except the owner question below.
- Spec 7 §25.3/§25.4 and READY comment updated with evidence.

## Next step
- Owner answer on device identity -> apply (a) or record (b) in spec 7 §25.4.
- Quiet-host (load < 2) cold-look timing: waiting job; add numbers to spec + READY.
- land submit --lane a --task 876; land wait; wt-done; post evidence on #189.

## Blockers/questions
- Owner (lane-msg 17485 on #832): key on Metal registry ID (schema change) or revise requirement (recommended).

## Last verification
- fin-sandbox 177/177; sandbox:suite worker 21 denied/0 uncontrolled; fin-workers macOS 18/18; finisherd 77 files 1163 passed; shader-cache TS 33 (+1 skip)
- e2e look/proxy/preview/listen/layers/reel/sandbox pass (render: #1039, pre-existing)
- cold look p50/p95 archive 99/117, unconfined 84/94, none 1373/1433 ms (load ~4.4); #810 scrub p95 89.0/90.1/87.4 ms
