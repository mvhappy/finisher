# arch-309-subject-bind (#309, D53 Task 2)

Goal: LOCAL, CONSOLE and device principals carry `subject: "owner"`; agent, MCP, plugin and
anonymous principals carry none; `PrincipalSchema` refuses a subject on a non-person kind.

Status: implemented and committed; stacked on arch-309-subject-contracts (Task 1).

Next step: merge into sp4c-edit-breadth after Task 1 lands there (owner's merge).

Blockers/questions: none.

Last verification: targeted vitest (pairing, handshake-vectors, stamped-author, plugins-data,
contracts, devices-store, tickets, hooks-credential, credentials, agent-credentials,
plugins-rights, remote-listener) green; cargo test -p fin whoami, cli_history, clippy green;
finisherd typecheck green; websocket/console stop-exit-code failures also fail on the base.
