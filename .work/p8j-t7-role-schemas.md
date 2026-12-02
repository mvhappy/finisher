# p8j-t7-role-schemas (#881, 8J Task 7)

Goal: role and saved-prompt schemas in `fin-plugin-api` (`definitions/`), JSON Schema export,
generated TS; finisherd decodes through fin-node `parseRole`/`parseSavedPrompt`.

Status: implementation committed (checkpoint); Rust definitions tests red->green (fin-plugin-api);
generated types, fin-node build and TS tests not yet run.

Next step:
- pnpm regen (commit generated files); clippy; fin-node test + build:test; finisherd agent vitests; gates.
- Opus review; merge origin/p5-8j-t4-egress again; after #877 lands merge sp4c-edit-breadth; land.

Blockers/questions: stacked on #877 (p5-8j-t4-egress); land only after it lands.

Last verification: cargo test -p fin-plugin-api definitions_role, definitions_saved_prompt, --lib: pass.
