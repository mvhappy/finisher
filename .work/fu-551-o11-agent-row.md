# fu-551-o11-agent-row

Goal: build O11 (#236) for confined Linux sessions (login PATH, home toolchains readable), then add
`(Profile::Agent, Os::Linux)` to READY (#551). Lands into sp4c-edit-breadth by the owner, not here.

## Status
- O11, READY row, review fixes (B1-B3, S1-S4, owner loopback/caches) and spec 7 text committed.
- Verified on an unloaded Linux host (kernel 7.0, no userns), counts in spec §25.3 and status.rs.

## Next step
- Owner: merge into sp4c-edit-breadth.

## Blockers/questions
- (none)

## Last verification
- tsc finisherd clean; cargo test -p fin-sandbox --features test-hooks 199 passed.
- vitest agent/hook/sandbox 180 files + exports-pin: 4260 pass, 12 skip, 2 fail outside the row
  (agent-command-of `analysis.get`: base lacks 8C Task 20a; agent-rpc start codes with pinned Codex: #792).
- e2e claude (launcher manual+auto), hooks, sandbox: pass with FIN_REQUIRE_LANDLOCK=1.
