# arch-323-details-core

Goal: D51 Task 4a (#323): typed, closed details for the core, store and cli error codes.

Status: 98 of 126 typed (core 54, store 39, cli 5); 28 Open with the reason beside each row.
Review blockers fixed: `item` on UNBOUND_PLACEHOLDER/NOT_FOUND, CONFLICT `lines`, the server's
HISTORY_REWOUND generations as numbers (fixture recaptured), cli_auth's CONFIRMATION_REQUIRED.

Next step: coordinator merges into sp4c-edit-breadth beside 4b and 4e (untyped.txt, DETAIL_KEYS
may conflict: union both sides, keep DETAIL_KEYS sorted).

Blockers/questions: none.

Last verification (2026-11-27, Linux, review fixes): cargo test -p fin-errors; fin-core lib +
events; clippy fin-core/fin-errors/fin -D warnings; pnpm -r typecheck; pnpm regen; strict full
`cargo test -p fin` (+ reruns at --test-threads=2): green but cli_output_schema (known
media.pcm) and cli_history (finisherd 30 s start deadline at load ~35; each test passed in one of
3 runs, no strict refusal); check-generated-types, file-size, error-ledger, rust-fmt,
sdk-surface, commit-messages; strict vitest on 7 rewind files (history.test.ts needs a
test-hooks fin-node build).
