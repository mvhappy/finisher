# plug-511-hook-payloads

- Goal: #511 option (a) (owner 2026-11-23): path strings in plugin-bound hook payloads are their file names (plan Task 22).
- Status: implemented (fin-core redact_value, fin-node pluginRedactPaths, plugins/host/hooks.ts forHandler), specs and changelog; review next.
- Next step: review; land only after the owner answers the #511 question (which strings: every string, recommended).
- Blockers/questions: owner question on #511 (comment 4224): every string value (a), exempt free-text fields (b), or keep http(s) URLs (c).
- Last verification: cargo test -p fin-core --test plugin_redact_value 2/2; clippy -p fin-core -p fin-node -D warnings ok; vitest plugins-hooks + hooks-engine + fin-node exports 67/67 (test-hooks addon rebuilt); finisherd typecheck ok.
