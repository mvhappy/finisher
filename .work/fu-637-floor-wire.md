# fu-637-floor-wire

Goal: #637 server half (blocks #317): the reader floor on the wire, as in storage.
`CommittedTx.minSchemaVersion` per served record, `minModelSchemaVersion` in the
`snapshot.get` project (one helper, `fin_store::served_project`, shared with the row).

Status: built and tested; awaiting review and merge into sp4c-edit-breadth.

Next step: review; on merge, re-capture `crates/fin/tests/fixtures/rpc` on a host that
builds fin-node (edited by hand here: keys added, values otherwise as captured at schema 9).

Blockers/questions:
- Served floor rule (`fin_core::upgrade::served_floor`): a newer record keeps its stored
  floor; any other is served decoded at this version, so with `floor_for(SCHEMA_VERSION)`.
  The client reads "absent" as `tx.schemaVersion`; confirm on arch-317-skew-rows.

Last verification (2026-11-24): fin-core, fin-store (one env failure: scan.rs
non_utf8_names_are_foreign on this tmpfs), fin bins, fin-wasm lib+pending+session, clippy,
gates 54/55 (exports-pin typecheck, untouched files). rpc_contract live replay not run
(no fin-node binary: codec submodules absent).
