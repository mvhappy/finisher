# sp8j-t11-pack-skills (#885, 8J Task 11)

Goal: `fin guide` topics from packs (`@pub/pack:slug`), a role's `prompt.skills` may name them,
`kind:skills` in `HOST_FEATURES`. Seam: `agent/definitions/pack-content.ts` (same file as Task 10's).

Status: implemented and green (guide tests, fin-plugin-api tests, regen clean); pushed to home.

Next step:
- Review; merge home/sp8j-t10-pack-prompts first (or after): expect trivial conflicts in `features.rs`,
  `host_api_features.rs`, `handbook.rs`, `tests/handbook.rs` (both add a kind row) and `wiring.ts`.
- Reconcile `GuideViewer` (skills.ts) with Task 10's `Viewer` (prompts.ts) into one type.

Blockers/questions: lands after #877, #881 and #882. `// T8:` in `pack-content.ts` is where the
manifest-backed source plugs in (until then `NO_PACK_CONTENT`); `SkillTopic` in `handbook.rs` is
a stand-in for Task 8's `definitions/skill.rs`.

Last verification: agent-guide-packs + agent-guide vitest 19/19; cargo test -p fin-plugin-api all
ok; pnpm regen clean; gates 60/62 (typecheck: saved-prompts-rpc.ts:45 and rust-fmt on Task 7's
files, both on the base, not this branch's).
