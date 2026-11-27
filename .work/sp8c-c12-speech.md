# sp8c-c12-speech
Goal: 8C Task 12 (#684): the `speech` analyzer in fin-analyze (speech, pcm, progress, engines), tests/speech.rs.
Status: built and reviewed (Opus: no blockers; findings 1-10 fixed, pt-BR sub-point rejected: detection has no regional token). Landing.
Next step: merge integration into the branch, rerun what it touches, land on sp4c-edit-breadth, comment #684, clean up.
Blockers/questions: none. Owed by another task: the SDK's Rust analyzer entry + Host->JobIo adapter + main.rs wiring (before Tasks 21/22).
Last verification: FIN_REQUIRE_MODELS=1 cargo test --release -p fin-analyze -- --test-threads=1: 26/26; cargo test -p fin-analyze (no models) ok; clippy, fmt clean; check:crate-age ok; regen no diff; gates 57/57.
