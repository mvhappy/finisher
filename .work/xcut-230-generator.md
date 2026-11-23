# xcut-230-generator

Goal: Task 2 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `scripts/gen-registries.mjs`, the `rpc-methods` mirror emitter, the `REGISTRIES_DRIFT` gate, generated `names_rpc_gen.rs`, `.gitattributes` union lines. Stacked on `xcut-230-regen`.

Status: implemented and verified; awaiting coordinator review (do not merge from here).

Next step: coordinator review, then land after `xcut-230-regen`.

Blockers/questions:
- Coordinator: the pin was a separate test file (`events.rs` is at 1494 of 1500 lines) and compared as a set (the hand list had `media.listen` out of order; the generated list is sorted).
- Coordinator: emitters also export `inputs` (paths the gate copies into its temp root) and `files` (`[{ path, empty }]`, read by `--list` without running `outputs`).
- Comment on #230 when this lands: union applies to generated mirrors only (spec correction 4).

Last verification (2026-11-23): gen-registries+check-registries+regen tests 30/30; fin-core events 38 passed; clippy -D warnings clean; finisherd diagnostics vitest 30/30; gates.mjs 51/51; `pnpm regen` clean tree exit 0, no diff; union merge check: two branches adding tags merge with no conflict (conflicts without union); misordered union result named by REGISTRIES_DRIFT, fixed by regen.
