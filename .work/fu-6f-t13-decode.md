# fu-6f-t13-decode

Goal: 6F Task 13: decoder pool, GOP fetch, frame ring, codec probe, decode harness rows.

Status: round-3 review fixed (removed-lane guard, reader in-flight count, owner-waiting gate); all tests pass.

Next step: controller review and merge into the batch branch.

Blockers/questions: none.

Last verification: preview test 137/137; tsc clean; playwright decode+smoke 23 passed 1 skipped (3 shells); new tests mutation-checked.
