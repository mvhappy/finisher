# Sub-project 9 release checklist

Work owed before the first packaged public release, from closed Gitea issues (`was #N`). Packaging is sub-project 9's; tick a line when it is built and tested.

## Packaging

- [ ] Assemble per-deliverable licence and copyright notices from the actual target and feature closure, and test the packaged notices: ring's Apache-2.0 and ISC texts, the pinned ONNX Runtime binary's notice closure, the AV1 codecs' BSD and patent texts, and the model and ONNX licence records (was #34).
- [ ] A release build ignores `FIN_NODE_BINARY_DIR`, the JS loader's test hook, which `packages/fin-node/native.js` reads unconditionally today; gate it like `FIN_RESOURCES_DIR` (was #36; also #169).
- [ ] Ship the control store's checkpoint worker: `apps/finisherd/src/control/db.ts` starts `new Worker(new URL("./checkpoint-worker.ts", import.meta.url))` on Node's type stripping, so a bundled finisherd ships that file next to `control/db.ts`, or a compiled `.js` with the URL changed (was #74).
- [ ] Ship `fin-workers` next to `fin-node` and sign it: macOS notarisation, Windows signing (was #85; spec 5 §6.12).
- [ ] A Windows code-signing certificate for signed builds (arch spike environment item E9; was #201).

## Contract gates

- [ ] The `fin` command rename, retire and remove gate, with the output-schema history differ (`OUTPUT_SCHEMA_BREAKING`, `OUTPUT_SCHEMA_UNCLASSIFIED`, `fin-output-breaks.json`); it removes `ALIAS_BEFORE_FIRST_RELEASE` from `scripts/check-registry.mjs`. Scope and the owner's alias rules (an alias is live in the release that ships the rename and retires at the next major cut) are in `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Task 1 item 4 and owner questions 1–3 (was #541).
