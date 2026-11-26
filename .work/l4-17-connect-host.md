# l4-17-connect-host

## Goal
#17 option C (owner 2026-11-26): through a proxy, CONNECT by host name; the local lookup is a
veto (any non-public answer refuses, no answer goes on by name); bounded inside the 10 s budget.

## Status
- Built in fin-fetch (policy veto, tunnel by name, resolver hands proxied hops no address).
- Tests in crates/fin-fetch/tests/proxy.rs; spec 8 §8.2 updated (rule, 3 s bound, residual).
- Review round 1 fixed: bracketed host names/zoned IPv6 refused (badUrl); veto resolves all
  answers itself; localhost names refused; IPv6 CONNECT form tested.
- Review round 2 fixed: hosts outside [a-z0-9.-_] refused (badUrl).

## Next step
- Re-review, then merge into sp4c-edit-breadth (not done here); close #17 after merge.

## Blockers/questions
- macOS/Windows cfg code not type-checked on this host (no C cross toolchain for ring/blake3);
  the change touches no cfg-gated code.
- The veto's >16-answer case is tested only through the test resolver; the production
  to_socket_addrs branch is run on a literal only (no portable offline name has >16 answers).

## Last verification
- cargo test -p fin-fetch: 21 unit + 11 download + 23 proxy, all pass.
- cargo clippy -p fin-fetch --all-targets -D warnings: clean (linux).
