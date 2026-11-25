# fu-545-model-text

Goal: #545 model-text half (owner Q1 yes, Q2 fixed word) per the design judge comment on #545 (2026-11-25).
Status: Q2 in-text done (a bare known root reads `<folder>`).
Next step: Q2 whole-string (`Roots::is_root` in `redact_value_in`); model text positions, roots in `pluginRedactProject`, position restore in `check_plugin_ops`; spec §3.5.
Blockers/questions: none.
Last verification: cargo test -p fin-core --test plugin_redact_text, --lib plugin_paths: pass.
