# arch-323-details-core

Goal: D51 Task 4a (#323): typed, closed details for the core, store and cli error codes.

Status: 98 of 126 typed (core 54, store 39, cli 5); 28 Open with the reason beside each row.

Next step: coordinator merges into sp4c-edit-breadth beside 4b and 4e (untyped.txt, DETAIL_KEYS
may conflict: union both sides, keep DETAIL_KEYS sorted).

Blockers/questions: none.

Last verification (2026-11-27, Linux): cargo test -p fin-errors; fin-core lib + events tests;
fin-plugin-sdk public_api; fin catalogue_details; clippy fin-core/fin-errors/fin -D warnings;
pnpm -r typecheck; FIN_STRICT_ERRORS=1 vitest over 48 finisherd test files (8 batches, green);
FIN_STRICT_ERRORS=1 FIN_REQUIRE_SERVER=1 cargo test -p fin over 17 cli test targets (green).
