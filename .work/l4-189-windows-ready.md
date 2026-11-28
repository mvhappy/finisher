# l4-189-windows-ready

## Goal
#189: fill the Windows rows of `fin_sandbox::status::READY` (agent, worker, hook), or record why
not (spec 7 §25.4) with a guard keeping `local.key` out of an agent's reach (owner: option B).

## Status
- worker, hook: rows added (tentative), Windows twins written (hooks-process, media_sandbox_windows).
- worker: escape probe spawn uses pipes (windows-2025 NUL failure, #228; lane b's 141fef954 same fix).
- agent: not filled (O10 keeps CLI sessions direct). Guard B built test-first: `--restricted`
  launcher, `windows::{secret,harden}`, keys.ts, main.ts, fin main. Not yet run on Windows.
- Shared cross-OS tests (lane a): escape_common "read auth/local.key"; agent-session-keys.test.ts.

## Next step
- PC run (queue: p3b, lane b, then us): fin-sandbox (restricted_windows, escape_windows, status...),
  fin-workers (host_*_windows, media_sandbox_windows), vitest hooks-*/agent-session-keys/jobs,
  pnpm sandbox:suite, e2e hooks, hook-start bench (archive/l4-189/hook-bench.test.ts),
  brokered/injection escape measurement for §25.4.
- Then READY comment + spec 7 §25.3/§25.4/§27.6 with the numbers; review; land.

## Blockers/questions
- Owner (lane-msg 12586, 12598): persistent secrets (a/b/c), injection/broker residual of B.

## Last verification
- clippy -D warnings: fin-sandbox (windows-gnu + linux), fin-workers tests (windows-gnu), fin, fin-node (linux).
- finisherd tsc ok; fin-sandbox status test 6/6; launch unit tests ok.
- Linux vitest (FIN_REQUIRE_LANDLOCK=1): agent-session-keys 2+1 skip, auth-keys-secret, hooks-process,
  fin-node exports(-pin), keys, agent-keys-reach: all pass.
