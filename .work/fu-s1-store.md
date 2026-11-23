# fu-s1-store

Goal: fin-store residuals: #431 (strict claim-set listing), #430 (props_devices no-remap check), #429 (a twin drops its lease and stops every project of its server id), #459 (guard in-flight test), #283 (snapshot syncing is not abandonment).

Status: done; Codex re-check 3 found no blockers; landing.

Next step: merge into sp4c-edit-breadth; open items below become Gitea issues.

Blockers/questions:
- #431 owner: retire a claim set that fails to parse for a grace period, or keep blocking first claims until it is removed by hand?
- Optional: an export already past ExportWrite when another project marks the id can still publish (predates; lease fence sees its own lease).
- Optional: the sibling test passes with the export-entry guards removed (the tick guard drops the lease first); add a case that marks during the import pass.
- Optional (#430): compare copied ids with their source records, not only "minted by some edit".

Last verification: round 3 (2026-11-23): fin-store devices/guard/compact_cleanup/props_devices, --lib server_id, fmt --check green; clippy rerun after the integration merge.
