# p0-t10-agents-pack — P0 Task 10 (#976): bundled @finisher/agents

Goal: roles, make-shorts and the 20 skills move into resources/plugins/bundled/agents; finisherd reads
agent content only through 8J's pack consumers; `editor` unresolved (NAME_UNQUALIFIED, enable fix) when off.

Status:
- Stacked on home/sp8j-t11-pack-skills; merged home/p8j-t8-manifest-content and home/sp4c-edit-breadth.
- Files git-mv'd, manifest + messages written; BUNDLED_PLUGINS gains finisher/agents.
- Source refactor done (not yet typechecked): content-wiring.ts, no default dirs in roles.ts/guide.ts,
  saved prompts take roleOf, RoleCatalogue host optional + short()/all(), PackContent.heldOff (enable fix),
  checkRoleTopics moved to definitions/skills.ts, bundled-packs.ts holds only BUNDLED_DEFAULT_ROLE.
- Design point (a): refusal at agent.session.start (planner resolves the role before any spawn).

- Test sweep written (support/agents-pack.ts, imports, guide/prompt/role suites), new
  test/agent-pack-agents.test.ts (8 TS tests), scripts (bundle-native-plugins, private-door-allow,
  deletion leg), Rust test paths. Nothing run yet.

Next step:
- Verify on pc-worker (t3code has no RAM): typecheck, the agent suites, Rust tests, gates; fix.
- Then: review subagent, plan as-built note, final commit `feat(agent): bundled @finisher/agents ...`.

Blockers/questions: none. Rust failing-first runs not done (t3code OOM).

Last verification: none yet.
