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

Next step:
- Tests: test/support/agents-pack.ts (BUNDLED_ROLES/BUNDLED_TOPICS from the pack folder); rewrite ~40
  test imports; new agent-pack-*.test.ts (the plan's 8 TS tests); Rust paths in fin-plugin-api, fin tests.
- scripts: bundle-native-plugins.mjs host dirs, private-door-allow.json stale entries, deletion RETURN_LEGS.
- Verify on pc-worker (t3code has no RAM): typecheck, the agent suites, Rust tests, gates.

Blockers/questions: none. Rust failing-first runs not done (t3code OOM).

Last verification: none yet.
