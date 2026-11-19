# sec-seccomp

## Goal
Gitea #187 (plan 7C Task 4): the Linux seccomp filter, wired after Landlock into the
launcher, the self-sandbox entry and the plugin spawner, with its escape tests, the flipped
residual suites, and the docs as built. Owner decision 2026-11-18: an agent writes it.

## Status
- Built, tested and pushed; waiting for the owner's review and merge.

## Next step
Owner review. On merge: close #187 citing the merge commit; delete this file in the merge.

## Blockers/questions
- Review: `SANDBOX_SOCKETS_EXPOSED` retired (code kept known); a `SIGSYS` kill is still not
  audited (forgeable); `agent` keeps UDP and `NETLINK_ROUTE`.
- Follow-up for 7D/7E: Claude Code's inbox socket and Codex's own Linux sandbox under the filter.

## Last verification
- `cargo test -p fin-sandbox --no-fail-fast`: all pass (linux_seccomp 14/14).
- `cargo test -p fin-workers --test host_sandbox --test family_test --test host_cgroup`: pass.
- `cargo test -p fin --test cli_endpoint_tcp`: 3/3. finisherd touched suites: 109 pass, 6 skip.
- clippy -D warnings (fin-sandbox, fin-workers, fin): clean. `node scripts/gates.mjs`: 40/40.
- `pnpm check:crate-age`: 538/538.
