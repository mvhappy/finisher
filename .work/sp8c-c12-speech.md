# sp8c-c12-speech
Goal: 8C Task 12 (#684): the `speech` analyzer in fin-analyze (speech, pcm, progress, engines), tests/speech.rs.
Status: pipeline over JobIo + Engines seams (judge ruling C) built; 16 fake-host rows pass; with-models rows next.
Next step: speech_end_to_end_on_fixture_clip (file-backed JobIo under tests/), point a1_fixture_tolerances at engines.rs, clippy/fmt/gates, As-built note.
Blockers/questions: none. Owed by another task: the SDK's Rust analyzer entry + Host->JobIo adapter + main.rs wiring (before Tasks 21/22).
Last verification: cargo test -p fin-analyze --test speech: 16 passed; fin-speech features + a0 pass.
