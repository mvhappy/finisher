# u2s3-t10-lifted-writer

Goal: U2 stage 3 Task 10 (the lifted single writer, §4.9.7 check 1), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: (a′) built (fin-store write/phase.rs, fin-node with_writer + door.rs, finisherd branch-locks.ts); 10.3 gate measured: not passed, (a″) not built; plan built notes and spec §4.9.7 check 1 written.
Next step: run the Done line's verification and the fin-store test-hooks set; then hand back (no merge here).
Blockers/questions: Task 7 (lane A) owns the one gate; write.rs's D2 fallback (an in-lock pass when the block needs no wait) should become per branch there. tick.rs touched: 2 re-export lines only.
Last verification: writer_phases 10/10, regression set ok, clippy fin-store+fin-node with/without test-hooks clean; vitest fin-node 62/62, finisherd 32/32 (before the door; re-run pending).
