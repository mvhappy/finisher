# sp8c-g26-sdk-analyzer (8C Task 26, Rust half; #684)

## Goal
SDK analyzer entry, fin-plugin-test `--profile analyzer`, fin-analyze Host adapter + main.rs,
echo-analyzer in rust-tools, real-binary rows. TS `defineAnalyzer` out of scope.

## Status
- Done: SDK `analyzer.rs` (+ tests/analyzer.rs), fin-analyze `host_io.rs`, main.rs, tests
  host_io.rs (progress while blocked) and binary.rs (model row needs ORT + fixtures).
- Judge (Fable) rulings: Q1-Q9 to record in Task 26's As-built note.

## Next step
- fin-plugin-test analyzer profile (fake host in/out, media.pcm, progress, cancel); echo-analyzer.
- Run the model rows; Opus review; plan As-built note; land.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-plugin-sdk --test analyzer; -p fin-analyze --test host_io --test speech --test binary (no models)
