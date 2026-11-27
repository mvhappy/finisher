# u2s3-t10-lifted-writer

Goal: U2 stage 3 Task 10 (the lifted single writer, §4.9.7 check 1), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: (a′) built; gate not passed, (a″) not built. Review round 1 fixed: B1 (gate restore counts armings), O1 (finisherd lock by id while busy), O2 (lease lost at the phase's fence re-acquired in the phase), O4 (flight guard test); O3 documented.
Next step: rerun the Done set after round 1, then hand back for review round 2.
Blockers/questions: Task 7 (lane A) owns the one gate: write.rs's D2 fallback (an in-lock pass when the block needs no wait) should become per branch there. tick.rs touched: 2 re-export lines only.
Last verification: writer_phases 14/14; projects+branch-locks 33/33; clippy fin-store with/without test-hooks clean (full Done set pending).
