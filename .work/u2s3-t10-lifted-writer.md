# u2s3-t10-lifted-writer

Goal: U2 stage 3 Task 10 (the lifted single writer, §4.9.7 check 1), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: fin-store (a′) built (`write/phase.rs`, tests/writer_phases.rs 9/9); fin-node commits and history writes run the phase (`engine::with_writer`), vitest writer-phases 3/3.
Next step: finisherd per-branch locks (open-project.ts, projects.ts, branch-locks.ts), then the 10.3 benchmark.
Blockers/questions: lane A's Task 7 edits tick/leases.rs, tick.rs, import/*, write/refuse.rs, export/*, compact/*; this branch touches tick.rs (2 re-export lines) only.
Last verification: writer_phases 9/9, lease regression set ok, clippy fin-store+fin-node with/without test-hooks clean, vitest fin-node writer-phases+storage+history+engine 62/62.
