# xcut-230-generator

Goal: Task 2 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `scripts/gen-registries.mjs`, the `rpc-methods` mirror emitter, the `REGISTRIES_DRIFT` gate, generated `names_rpc_gen.rs`, `.gitattributes` union lines. Stacked on `xcut-230-regen`.

Status: review fixes done (per-file stages, `node:`-only emitter imports under a resolve hook, tag check = fin-core `NAME_PATTERN`, repo-root default and `GEN_REGISTRIES_NO_EMITTERS`); awaiting coordinator re-review (do not merge from here).

Next step: coordinator re-review, then land after `xcut-230-regen`.

Blockers/questions:
- Coordinator: the pin was a separate test file (`events.rs` is at 1494 of 1500 lines) and compared as a set (the hand list had `media.listen` out of order; the generated list is sorted).
- Lane B: the emitter interface is the plan's Task 2 "Emitter interface" paragraph (files carry `stage`; `outputs(root, stage)`; static imports `node:` only).
- Comment on #230 when this lands: union applies to generated mirrors only (spec correction 4).

Last verification (2026-11-23): gen-registries+check-registries+regen tests 50/50 on Node 24.22 and 26.13; check-registries clean (from root and from a subdirectory); gates.mjs: see the commit after this one if it differs.
