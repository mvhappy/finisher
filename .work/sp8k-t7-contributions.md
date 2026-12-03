# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- 11a landed (5ed16620798e); integration merged through 12ef6038c (13cdc7e12), regen drift 6544f1359.
- Audit hardening done: pack template names and installed packs read through no link (local-packs.ts, wiring.ts, package-files.ts; fin-node validation over LinkFreeDirFiles, manifest_read.rs; fin-registry store scan); frame CSP panel origin from the package (headers.ts). Codex re-checks fixed through 83d6c32b2. Judge (Fable) accepted the scope and both rejections; its two asks done: `fin-plugin validate` reads through no link (f79ab568d, 48232fb25, 7f2944990), stale validate_dir_with comments (42ca469a2); Opus review of those and of the 13cdc7e12 wiring.ts merge clean.
- Rejected (in the land entry): by-path swap-and-restore races (need write access to the user's own package folder, an ancestor or the file; fc §5.8, pl §24.4); transient read_dir I/O mapped to "no manifest" (pre-existing class: read errors already were).

Next step:
- `land submit --lane a --task 917 --skip-check`, report the entry id and SHA to lane a.

Blockers/questions:
- None.

Last verification: 7f2944990 on t3code: new CLI test fails on 6c2ab9b9c and passes; cargo test fin-plugin-cli (4 suites), fin-registry lib 19/19, fin-node registry_host 8/8, fin-errors ok; clippy fin-plugin-cli, fin-registry, fin-node -D warnings ok; regen no drift; pnpm gates 66/66; land-plan test ok. Earlier (6544f1359): vitest 13 files/144 tests, bench cold p95 49.45 ms.
