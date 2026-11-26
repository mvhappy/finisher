# fu-551-o11-agent-row

Goal: build O11 (#236) for confined Linux sessions (login PATH, home toolchains readable), then add
`(Profile::Agent, Os::Linux)` to READY (#551). Lands into sp4c-edit-breadth by the owner, not here.

## Status
- fin-sandbox `profile::user_toolchains` + `data/linux/toolchain-home.txt`; napi `sandboxUserToolchains`.
- finisherd `sandbox/login-path.ts` (interactive login shell, plain login fallback), `agent/sandbox-toolchain.ts`.

## Next step
- Confined vitest (`agent-sandbox-toolchain.test.ts`), build fin-node, run it; then READY row + mirrors,
  e2e claude/sandbox stop forcing the row; spec 7 §8.6.3/§8.6.5/§25.3; drop TODO(owner O11).

## Blockers/questions
- Loopback for local MCP servers on Linux not built (Landlock limits TCP connect by port only).

## Last verification
- cargo test -p fin-sandbox --lib toolchain: 7 passed.
