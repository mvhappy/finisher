# spike-245-node-lts

Goal: spike #245, finisherd on its own signed Node LTS with Electron's runAsNode fuse off (arch D35, §24 (c)).

Status: macOS result recorded in the arch spec (§24 (c), D35) and the sub-project 5 spec's Node line. Not merged; the coordinator reviews and lands it.

Next step: coordinator review and merge into the integration branch; #245 stays open until the Node 26 move lands.

Blockers/questions:
- Owed (owner): Developer ID signing and notarisation, which need a signing account; then re-check that library validation can stay on.
- Owed: Windows and Linux runs; cold-cache numbers (`purge` needs sudo).
- Pending (owner approval asked): the move to Node 26 LTS, scoped in arch §24 (c); #245 stays open until it lands.
- Owed: a media job end to end from the signed bundle under the hardened runtime.

Last verification (2026-11-28, Apple M4, macOS 27): fuse read Disabled; ELECTRON_RUN_AS_NODE ignored; codesign verify strict passes, spctl rejected (expected); fin-node .node and fin-workers load from the bundle; console principal and self-pairing from the main process pass; cold start 32+32 runs; finisherd pairing/dpop/control/http-front suites pass on Node 26.13.1 (65/65).
