# arch-325-tool-names (D54 Task 5, #325)

Goal: registry names map to MCP/model tool names, pinned by a gate (plan 2026-11-23-arch-fin-commands.md, Task 5).

Status: review blocker B1 (hashed form held `__` when the 26th character is `_`) and wording O1 (reason for the 48 limit) fixed; sp4c-edit-breadth merged in.

Next step: re-review, then merge into sp4c-edit-breadth (not done by this branch).

Blockers/questions: none.

Last verification: contracts tests 125/125, cargo test -p fin registry 46/0, clippy clean, check-registry tests 12/12 and check ok, gates 53/53 (base sp4c-edit-breadth).
