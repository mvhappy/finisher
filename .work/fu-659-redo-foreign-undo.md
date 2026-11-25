# fu-659-redo-foreign-undo

Goal: refuse a redo of an undo another author wrote (#659, owner ruling 2026-11-25, option 2).

Status: rule built in fin-core `plan_redo` (`refuse_foreign`); fin-core, fin-store and
agent-rollback vitest tests; spec 7 §5.3 and spec 4 `fin redo` amended.

Next step: coordinator pushes to Gitea and merges into sp4c-edit-breadth; close #659 there.

Blockers/questions:
- Persons compared by stack key (all persons = owner, arch D44), not by author label: the
  ruling's "person A vs person B" cannot differ in the open core until subjects exist.

Last verification (2026-11-25): fin-core tests, fin-store --test undo, agent-rollback vitest,
clippy -D warnings (fin-core, fin-store), fmt --check, gates: all pass.
