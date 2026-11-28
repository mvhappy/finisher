# l4-189-windows-ready

## Goal
#189: fill the Windows `worker` and `hook` rows of READY if they validate; Windows `agent` row stays
out (owner 2026-11-28): B (restricted tree) + (d) (marker-SID deny on the secret set) as defence
in depth, and a boundary design note (spec 7 §25.7).

## Status
- worker, hook: rows added (tentative); Windows twins in hooks-process, media_sandbox_windows.
- worker: escape probe spawn uses pipes (windows-2025 NUL failure, #228; lane b's 141fef954 same fix).
- B + (d) built test-first, not yet run on Windows: `--restricted` launcher (logon SID deny-only,
  restricting SIDs + marker), `windows::{secret,harden}`, keys.ts, main.ts, fin main.
- Spec 7: §25.4 bullet (B + (d), residuals), §25.7 design note. READY comment/§25.3/§27.6 owed.
- Shared tests with lane a (keep names): escape_common "read auth/local.key"; agent-session-keys.test.ts.

## Next step
- PC run (after lane b): fin-sandbox (secret_windows, restricted_windows incl. --ignored residual,
  escape_windows, container_windows, status...), fin-workers (host_*_windows, media_sandbox_windows),
  vitest hooks-*/agent-session-keys/agent-server-data-windows/jobs/sandbox-status, fin tests,
  pnpm sandbox:suite, e2e hooks, hook bench (archive/l4-189/hook-bench.test.ts).
- If (d) fails AccessCheck: fall back to (a), record why.
- Then numbers into READY/spec, review subagent, land submit --lane l4 --remote home.

## Blockers/questions
- Owner: am-qb-bash-unconfined (lane a asks); recorded as pending residual.

## Last verification
- clippy -D warnings: fin-sandbox (windows-gnu + linux), fin-workers tests (windows-gnu), fin, fin-node (linux).
- Linux vitest: agent-session-keys 2+1 skip, auth-keys-secret, hooks-process, fin-node exports, keys: pass.
