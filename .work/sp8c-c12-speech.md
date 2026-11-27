# sp8c-c12-speech
Goal: 8C Task 12 (#684): the `speech` analyzer in fin-analyze (speech, pcm, progress, engines), tests/speech.rs.
Status: built; fake-host rows and model rows pass; As-built note written, box ticked. In review.
Next step: Opus review of git diff home/sp4c-edit-breadth...HEAD; fix findings; merge integration; land.
Blockers/questions: none. Owed by another task: the SDK's Rust analyzer entry + Host->JobIo adapter + main.rs wiring (before Tasks 21/22).
Last verification: FIN_REQUIRE_MODELS=1 cargo test --release -p fin-analyze -- --test-threads=1: 23/23; cargo test -p fin-analyze (no models) ok; clippy -D warnings clean; fmt clean; check:crate-age ok; regen no diff.
