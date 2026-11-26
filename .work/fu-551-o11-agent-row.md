# fu-551-o11-agent-row

Goal: build O11 (#236) for confined Linux sessions (login PATH, home toolchains readable), then add
`(Profile::Agent, Os::Linux)` to READY (#551). Lands into sp4c-edit-breadth by the owner, not here.

## Status
- Code, tests, READY row, e2e scripts and spec 7 text committed; verified on an unloaded host.
- Spec §25.3's agent-row validation note filled with the results.

## Next step
- Owner: merge into sp4c-edit-breadth.

## Blockers/questions
- Loopback for local MCP servers on Linux not built (Landlock limits TCP connect by port only): owner.

## Last verification
- vitest O11/status/exports-pin 4 files 26/26; agent/hook/sandbox set 180 files: 4250 pass, 12 skip,
  1 fail (agent-command-of `analysis.get`: base lacks 8C Task 20a, gone on sp4c-edit-breadth).
- cargo test -p fin-sandbox --features test-hooks: all pass; tsc finisherd clean.
- e2e claude (launcher manual+auto), hooks, sandbox: pass with FIN_REQUIRE_LANDLOCK=1.
