# arch-331-look-fit

Goal: #331, `fin look` with no `--size` fits the model's image limit (2000 px long side), keeping the aspect.
Status: implemented (look.rs fit, images.json single source, tool-images side from it, specs); review pending.
Next step: full verification set, then Codex review, then land.
Blockers/questions: none (design review: nothing to escalate). Follow-up filed: #362 (byte cap).
Last verification: cargo test -p fin --bin fin look/images (4 ok); cargo test -p fin --test cli_look_fit_online (ok, rendered); vitest agent-builtin-images (29 ok).
