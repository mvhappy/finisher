# fu-711-redact-equivalence

Goal: #711 — the randomized equivalence test of the plugin text redaction compares case folding and non-ASCII roots; fix what it finds; decide on `|`/`&` runs.
Status: implemented. Reference keeps a char-wise prefix_len; new pieces and folded roots found a real miss (a char folding to ASCII, KELVIN SIGN, at a root occurrence's head was keyed by its raw bytes in `by_pair`), fixed in `Roots::starting`. `|`/`&` kept as openers that never end a run (ending it would leak a folder's tail, `R&D`), pinned by a test and the module docs.
Next step: run `pnpm gates` on this branch (paused by the owner's reorder before it ran), then review and merge into sp4c-edit-breadth.
Blockers/questions: none. The spec's #545 bullet (sp8 §3.6) is left alone here: fu-697-hook-roots edits the same line.
Last verification: 2026-11-25 4d4dc2d4f — before the fix the equivalence test and the KELVIN SIGN test fail, after: cargo test -p fin-core --lib plugin_paths::text 2/2, --test plugin_redact_text 11/11, plugin_paths/plugin_redact_value/plugin_model_text pass; clippy -p fin-core clean. Not run: pnpm gates.
