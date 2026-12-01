# sp8l-t3-sdk-file-commands (#936, 8L Task 3)

Goal: SDK entry points for file commands (Rust + TS); apply review fixes.
Status: review fixes done and verified; submitted to the land queue.
Next step: land wait; then 8L Task 4.
Blockers/questions: none.
Last verification: cargo test/clippy/fmt -p fin-plugin-sdk, plugin-sdk vitest 105/105 + tsc, fin-node builds, gates 62/62; fail-without-fix proofs for floor, rev pin, short input (Rust and TS).
