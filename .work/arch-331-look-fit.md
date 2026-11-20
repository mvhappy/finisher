# arch-331-look-fit

Goal: #331, `fin look` with no `--size` fits the model's image limit (2000 px long side), keeping the aspect.
Blockers/questions: none (design review: nothing to escalate). Follow-up filed: #362 (byte cap).
Status: implemented, Codex review no blockers (3 nits fixed).
Next step: land.
Last verification: cargo test --workspace ok; pnpm test 5607 ok; gates 41/42 (rustfmt, fixed; check-rust-fmt ok); cli_look_fit_online ok; clippy -p fin clean.
