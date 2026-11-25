# fu-550-plugin-aliases

Goal: #550 command aliases for plugin commands, Tasks 1-4 of the design judge comment on #550 (2026-11-25), plus the spec lines.
Status: built and committed: manifest field, validator, host feature; host record (plugins 0008); naming, rules, hooks; plan warning `commandsRemoved`; spec lines.
Next step: review, then merge into sp4c-edit-breadth (coordinator).
Blockers/questions: owner-level (a)-(d) on #550 (gate window, publish gate, bundled plugins before first release, invocation parity) wait; (e) built as recommended (names kept after uninstall).
Last verification: cargo tests and clippy (fin-plugin-api, fin-registry), finisherd typecheck, vitest agent-/plugins-/plugin-/hooks- suites, pnpm gates (see the branch report).
