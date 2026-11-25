# fu-693-sdk-output-dir

Goal: #693 — an output that is a directory answers PLUGIN_OUTPUT_INVALID {reason: notRegular} in both plugin SDKs, as the README says.
Status: implemented. TS `files.ts` maps EISDIR to notRegular; Rust `fin-shm` `create_output` reads a create/replace failure where a directory has the name as notRegular (was io), so the Rust SDK answers the same.
Next step: review, then merge into sp4c-edit-breadth (coordinator).
Blockers/questions: none. Unrelated, already failing on the base: plugin-sdk index.test.ts "{tx} and {data} become a CommandOut" (MODEL_SCHEMA 8 vs SCHEMA_VERSION 10).
Last verification: 2026-11-25 — cargo test -p fin-shm --test outputs and -p fin-plugin-sdk --test roots fail before the fix (io), pass after; vitest packages/plugin-sdk/test 81 passed, 1 failed (the pre-existing MODEL_SCHEMA test); pnpm gates all 56 passed. Not run: plugin-sdk tsc alone, Windows.
