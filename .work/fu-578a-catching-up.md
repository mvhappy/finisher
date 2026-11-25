# fu-578a-catching-up (#578, part a)

Goal: a differing seed (`seedDiffers.<b>`) makes `b` and its descendants read-only,
`CATCHING_UP`, for every writer and as a merge/pick/drop/fork source (spec 4 §3.8).

Status: gate built in the write path (`WriteCtx::refuse_catching_up`), status lists the
branches (`SEED_DIFFERS` `details.readOnly`), spec updated. Stacked under
`fu-578b-live-rebuild` (in-session rebuild and swap).

Next step: coordinator review; lands with or before fu-578b.

Blockers/questions: none.

Last verification: see the latest commit message.
