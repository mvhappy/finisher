# fu-6f-t13-decode

Goal: 6F Task 13: decoder pool, GOP fetch, frame ring, codec probe, decode harness rows.

Status: round-2 review fixed (shared-frame refcount, gen check, borrow rule, hold-back jump); all tests pass.

Next step: controller review and merge into the batch branch.

Blockers/questions: none.

Last verification: preview test 130/130; tsc clean; playwright decode+smoke 23 passed 1 skipped (3 shells); gates 57.
