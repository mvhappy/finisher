# l4-1034-av1-fixture (#1034)
Goal: no vitest test runs cargo for the AV1 fixture; globalSetup builds the make_fixture example, makeAv1Fixture execs it.
Status: implemented, verified, Opus-reviewed; landing via `land submit --lane l4 --task 1034`.
Next step: land wait; then wt-done --into home/sp4c-edit-breadth, close #1034 citing the merge SHA.
Out of scope: plugins-sdk-e2e.test.ts beforeAll runs `cargo build -p example-rust-tools` (non-default crate); packages/preview/harness specs run cargo (Playwright, not vitest).
Last verification: 3 media files 3x prebuilt and 3x CI=true with the target dir's cargo lock held: 118/118 each.
