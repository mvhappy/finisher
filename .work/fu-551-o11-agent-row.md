# fu-551-o11-agent-row

Goal: build O11 (#236) for confined Linux sessions (login PATH, home toolchains readable), then add
`(Profile::Agent, Os::Linux)` to READY (#551). Lands into sp4c-edit-breadth by the owner, not here.

## Status
- Code, tests, READY row, e2e scripts and spec 7 text committed (ec3ee53ec, af8975118).
- Unverified: everything needing fin-node natives (vitest set, confined test, e2e).

## Next step
- Build natives on an unloaded host: `pnpm --filter @finisher/fin-node build`, then `build:test`.
- vitest: sandbox-login-path, agent-sandbox-toolchain, sandbox-status, exports-pin, then the
  agent/hook/sandbox set; e2e claude, hooks, sandbox. Fill spec §25.3 "Validation" agent sentence.

## Blockers/questions
- Loopback for local MCP servers on Linux not built (Landlock limits TCP connect by port only): owner.
- Native build killed at the 2 h limit on this host (load 50-60).

## Last verification
- cargo test -p fin-sandbox --lib toolchain: 7 passed; --test status: 6 passed; tsc finisherd clean.
