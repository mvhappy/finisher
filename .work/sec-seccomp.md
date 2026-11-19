# sec-seccomp

## Goal
Gitea #187 (plan 7C Task 4): the Linux seccomp filter, wired after Landlock into the
launcher, the self-sandbox entry and the plugin spawner, with its escape tests, the flipped
residual suites, and the docs as built. Owner decision 2026-11-18: an agent writes it.

## Status
- [x] filter: `crates/fin-sandbox/src/linux/{seccomp,syscalls}.rs` (seccompiler 0.5.0)
- [x] wired: `linux/apply.rs` (launcher, self_apply), `spawner/mod.rs` (plugin pre_exec), status
- [x] tests: `tests/linux_seccomp.rs`, `tests/cases/seccomp.json`, flipped residual cases
- [x] finisherd: `SANDBOX_SOCKETS_EXPOSED` retired (no longer true)
- [x] docs: plan Decision 11 / Task 4, sp7 spec §8.3 and §25, README limits
- [x] fin-sandbox suite green
- [ ] host_sandbox (test.spawn now uses pipes), fin endpoint, finisherd tests, gates, mutants

## Next step
Run the verification; fix what fails; commit; push to home.

## Blockers/questions
- Review: retiring `SANDBOX_SOCKETS_EXPOSED` (code kept known), SIGSYS still unaudited.

## Last verification
`cargo test -p fin-sandbox --no-fail-fast`: all pass (linux_seccomp 14/14). crate-age: 538/538 ok.
