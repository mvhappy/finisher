# fu-757-not-yet-order

Goal: #757: notYet raised after every spec-free check in item.insert, transition.set,
item.move, effect.add; extend the replay-vs-client pin (tests/source_frame_modes.rs).

Status: implemented with tests (fin-core tests/not_yet_order.rs); spec "As built (#757)".

Next step: coordinator review and merge into sp4c-edit-breadth; then close #757.

Blockers/questions: none.

Last verification: cargo test -p fin-core (all pass), clippy -D warnings fin-core, fmt.
