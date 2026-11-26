# u2s3-t13a-formats

Goal: U2 stage 3 Task 13a (plan 2026-11-26-u2-stage3-branch-leases.md): project file 4/4, database 16/16 (`m0016` `lease_branches`), stage-2 folders open `OLD_LAYOUT`.
Status: implemented and verified; `open.rs`/`create.rs` untouched (the gate needed no change).
Next step: review, then merge into sp4c-edit-breadth. Task 13b (the floor) follows Tasks 6 and 10.
Blockers/questions: none. Do not edit Task 6's files (lease/**, tick/**, write*, lib.rs, export/**, import/**, branch/**, status/**).
Last verification (2026-11-26): fin-store --features test-hooks: fixtures_u2s2, old_layout, migrations, newer_lease, --lib (267), format_v2/v3/v4, schema8_db, older fixtures and the lease regression set green; fin rpc_contract green; cargo check fin-store-xhost/fin-node/fin --all-targets ok; clippy fin-store -D warnings clean; pnpm gates all 57 passed.
