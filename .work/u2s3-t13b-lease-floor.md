# u2s3-t13b-lease-floor

Goal: U2 stage 3 Task 13b (the lease_branches floor across restarts), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: built (tick/floor.rs, the floor in every acquisition, raises in the write txn / own txn / compaction start); tests/lease_floor.rs 9 green; plan built notes and spec as-built line written.
Next step: full fin-store suite (test-hooks), fin-node, clippy both ways, pnpm gates; then final report.
Blockers/questions: none.
Last verification: cargo test -p fin-store --features test-hooks --test lease_floor: 9 passed (mutations: floor ignored -> 5 fail; compaction raise removed -> 1 fails).
