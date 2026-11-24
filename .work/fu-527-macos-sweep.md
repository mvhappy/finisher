# fu-527-macos-sweep

Goal: #527, the marked orphan sweep on macOS via a structured environment read (KERN_PROCARGS2 through fin-node).
Status: review findings applied (flaky live poll, pid-list refill, docs §25.4 and the 7E note); pending owner review.
Next step: owner review; then merge (fu-526-crash-sweep stacks on it and has this merged in).
Blockers/questions: none open; macOS 27 platform-binary residual now in spec §25.4 (structural fix: §25.5 launcher tracking descendants).
Last verification: cargo test -p fin-node --test proc_env (8 passed); clippy -p fin-node --tests --lib --features test-hooks -D warnings clean; vitest agent-marked-sweep macOS live case 10/10; tsc; check-file-size; check-commit-messages. Not run: Linux clippy (list_with_room is unused off macOS, as parse_procargs2 already is).
Load flake (not this branch's code): agent-marked-sweep "a retry resumes where the last scan was cut off" fails under load avg ~200+.
