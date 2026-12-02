# p0-t10-agents-pack — P0 Task 10 (#976): bundled @finisher/agents

Goal: roles, make-shorts and the 20 skills move into resources/plugins/bundled/agents; finisherd reads
agent content only through 8J's pack consumers; `editor` unresolved (NAME_UNQUALIFIED, enable fix) when off.

Status:
- Stacked on home/sp8j-t11-pack-skills; merged home/p8j-t8-manifest-content and home/sp4c-edit-breadth.
- Implementation, test sweep, as-built note and the Opus review's fixes are committed.
- Design point (a): refusal at agent.session.start (planner resolves the role before any spawn).
- Review findings not fixed, each with its reason:
  - heldOff is silent when a disabled pack's folder is gone: the generic fix still applies.
  - guide for an agent whose role is unresolved: the person listing; that is an error path only.
  - resume after a disable: NAME_UNQUALIFIED is the intended refusal.

Next step:
- Verify on pc-worker (t3code has no RAM): typecheck, the agent suites, Rust tests, clippy, fmt, gates; fix.
- Final commit `feat(agent): bundled @finisher/agents replaces the role, prompt and skill files`.
- Land after c's #883–#885 land: merge home/main, re-verify, land submit.

Blockers/questions: c's T9–T11 not landed. Rust failing-first runs not done (t3code OOM).

Last verification: pc-worker at 2f47e651e: node script tests 57/57 and check-private-door pass; rest queued.
