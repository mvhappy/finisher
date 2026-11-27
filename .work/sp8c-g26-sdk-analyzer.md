# sp8c-g26-sdk-analyzer (8C Task 26, Rust half; #684)

## Goal
SDK analyzer entry, fin-plugin-test `--profile analyzer`, fin-analyze Host adapter + main.rs,
echo-analyzer in rust-tools, real-binary rows. TS `defineAnalyzer` out of scope (box left open).

## Status
- Built and reviewed (one Opus review); review fixes in. As-built note in the plan.

## Next step
- Final checks (clippy, fmt, regen, gates); merge into sp4c-edit-breadth; comment on #684.

## Blockers/questions
- none

## Last verification
- FIN_REQUIRE_MODELS=1 cargo test --release -p fin-analyze -- --test-threads=1 (see plan note)
