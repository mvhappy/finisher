# p0-t9-no-builtin-templates (#975, lane l2)
Goal: kernel compiles in no format template; formats fork + deletion legs (plan Task 9).
Status: implemented + reviewed (fixes applied); e2e fork+deletion running; then merge integration, delete this file, land submit.
Next step: e2e result; clippy rerun; merge home/sp4c-edit-breadth; land submit --lane l2 --task 975.
Blockers/questions: none.
Last verification: cargo test -p fin-media --test export_templates ok; clippy fin-media/fin-node/fin-workers -D warnings ok.
