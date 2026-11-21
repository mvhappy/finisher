# p3-7c-task16

## Goal
7C Task 16 (#189) checkpoint: Linux and macOS suite results, the plugin profile's system read
roots (decision A), records in the plan and spec 7 §25.3. READY stays empty; plugin rows land
with 8B Task 16 (#193); Windows on its own branch from win-followups (#188).

## Status
- Decisions A–L recorded in the plan; A built and reviewed (Codex): narrowed Linux list, empty
  macOS list, stale RW arm removed, macOS sh wrapper no longer leaks PWD/SHLVL.
- Issues filed: #424 (worker row), #425 (agent/hook rows).

## Next step
- macOS run of 5df78b58 (sandbox:suite, fin-sandbox tests, plugins-host-family).
- Full set on Linux (cargo test --workspace running; pnpm test, gates), land, keep #189 open.

## Blockers/questions
- Owner (C): macOS rows need a macOS 26 run (owner 2026-11-18); only macOS 27 here.
- Owner (F): an ABI 3 kernel and a Landlock-disabled boot are needed before the Linux plugin
  row; a local VM needs host setup (approval).
- Owner: a `lxc` call on the Linux build host ran Ubuntu's lxd-installer, which installed and
  started the `lxd` snap; its daemon set kernel.apparmor_restrict_unprivileged_userns=0.
  Undo needs root: `sudo snap remove --purge lxd` and
  `sudo sysctl kernel.apparmor_restrict_unprivileged_userns=1`.
- Owner (G): a @dev plugin folder inside Documents/Desktop/Downloads can't run where the
  profile is enforced; recommended: refuse with a clear fix (fail-closed meanwhile).

## Last verification
- Linux: cargo test -p fin-sandbox --features test-hooks ok; clippy (workspace, -D warnings) ok;
  sandbox:suite 0 failed (agent 2 uncontrolled: links_mounts cases whose unconfined control
  fails now that the host allows user namespaces; namespace_linux 10 ok).
- macOS 27 (341b5f3c): sandbox:suite 0 failed; fin-sandbox tests ok.
