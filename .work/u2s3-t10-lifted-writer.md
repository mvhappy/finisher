# u2s3-t10-lifted-writer

Goal: U2 stage 3 Task 10 (the lifted single writer, §4.9.7 check 1), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: (a′) built in fin-store (`write/phase.rs`), fin-node (`engine::with_writer`) and finisherd (`branch-locks.ts`: project lock shared + branch locks in id order).
Next step: the 10.3 gate benchmark on (a′) (writer_bench.rs: per-branch locks, phased writes, FIN_BENCH_ITEMS, multi-op and rebasing mix), numbers into the plan.
Blockers/questions: lane A's Task 7 edits tick/leases.rs, tick.rs, import/*, write/refuse.rs, export/*, compact/*; this branch touches tick.rs (2 re-export lines) only.
Last verification: writer_phases 9/9, regression set ok, clippy clean; vitest fin-node 62/62; finisherd branch-locks+projects 32/32.
