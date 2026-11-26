# fu-762b-rebuild-gates
Goal: #762 open items: folder_io_gate (try_reconnect), Windows seed_live_rebuild LEASE_LOST, ROLLBACK TO change count.
Status: all three changed; verification running.
Next step: cargo test -p fin-store, clippy (+windows-gnu if installed), fmt, pnpm gates; push; report.
Blockers/questions: no Windows run here (item 2 fixed by reading; #755 pattern).
Last verification: pending.
