# plug-511-hook-payloads

- Goal: #511 option (a) (owner 2026-11-23): path strings in plugin-bound hook payloads are their file names (plan Task 22).
- Status: implemented; Fable review (fresh context; Codex at its usage limit) approved, its findings taken (well-formed strings, error code in the detail, float_roundtrip declared, tests). Ready to land once the owner answers.
- Next step: review; land only after the owner answers the #511 question (which strings: every string, recommended).
- Blockers/questions: owner question on #511 (comment 4224): every string value (a), exempt free-text fields (b), or keep http(s) URLs (c).
- Last verification: cargo test -p fin-core --test plugin_redact_value 2/2; clippy ok; vitest plugins-hooks + fin-node plugin-redact + exports 32/32, hooks-engine earlier 67/67 run (test-hooks addon rebuilt); typecheck ok.
