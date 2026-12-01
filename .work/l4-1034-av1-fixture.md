# l4-1034-av1-fixture (#1034)
Goal: no vitest test runs cargo for the AV1 fixture; globalSetup builds the make_fixture example, makeAv1Fixture execs it.
Status: implemented (fresh-bins FRESH_BINS entry, media.ts, land-rust-tests build check + tests); verifying.
Next step: verify (3 media files x3, prebuilt and with cargo lock held), tsc, gates --fast, check-test-waits, Opus review, land submit.
Blockers/questions: none.
Out of scope (report): plugins-sdk-e2e.test.ts beforeAll runs `cargo build` (non-default crate rust-tools); packages/preview/harness specs run cargo (Playwright harness, not vitest).
Last verification: land-rust-tests.test.mjs passes.
