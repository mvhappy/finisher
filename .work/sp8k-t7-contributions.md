# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- 11a landed (5ed16620798e); integration merged through 12ef6038c (13cdc7e12), regen drift 6544f1359.
- Audit hardening done: pack template names and installed packs read through no link (local-packs.ts, wiring.ts, package-files.ts; fin-node validation over LinkFreeDirFiles, manifest_read.rs; fin-registry store scan); frame CSP panel origin from the package (headers.ts). Codex re-checks fixed through 83d6c32b2.
- Rejected (in the land entry): by-path swap-and-restore races (need write access to the user's own package folder, an ancestor or the file; fc §5.8, pl §24.4); transient read_dir I/O mapped to "no manifest" (pre-existing class: read errors already were).

Next step:
- `land submit --lane a --task 917 --skip-check`, report the entry id and SHA to lane a.

Blockers/questions:
- None.

Last verification: 6544f1359 on t3code: pnpm gates 66/66, land-plan test ok, cargo test fin-errors, fin-plugin-api, fin-node registry_host 8/8, fin-registry lib 19/19, clippy fin-plugin-api and fin-node -D warnings ok, vitest 13 files/144 tests ok, bench cold median 15.54 ms / p95 49.45 ms (budget 50).
