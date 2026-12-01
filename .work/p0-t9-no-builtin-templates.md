# p0-t9-no-builtin-templates (#975, lane l2)
Goal: kernel compiles in no format template; formats fork + deletion legs (plan Task 9).
Status: Rust (fin-media fixture/pack_fixtures, fin-node napi removal, workers tests) + clippy done; TS tests moved to pack helper; fin-node build:test running.
Next step: vitest for touched files; fork.mjs formats leg (fork-formats.mjs); deletion real-render leg; regen; plan tick; review; land.
Blockers/questions: none.
Last verification: cargo test -p fin-media --test export_templates ok; clippy fin-media/fin-node/fin-workers -D warnings ok.
