# sp8j-t11-pack-skills (#885, 8J Task 11)

Goal: `fin guide` topics from packs (`@pub/pack:slug`), a role's `prompt.skills` may name them,
`kind:skills` in `HOST_FEATURES`. Seam: `agent/definitions/pack-content.ts`.

Status:
- Stacked on T10 (on T9: T8 1a88c71d3, T4b eb267b9ec, final T7 2f12e1be2, final #877 9bd2cf958). The manifest-backed reader
  lists skills (T8's `Skill`, `parseSkill`); `prompt.skills` takes T8's name rule (`name_ref`).
- Review items fixed: 1 (production reader), 3 (start checks bare slugs against host topics and
  bundled packs' skills), 6 (`@a/cuts:rough-cut` refused), 7 (synthetic path); optional ones done.
- Items 4 and 5 rejected (reasons in the T11 commit message).
- Assembly refuses duplicate skill slugs (two packs, or a pack and a host topic).

- Codex review blocker 5 fixed: a bare slug only packs define is NAME_UNQUALIFIED with the
  caller-visible qualified ids (a developer pack's stays unknown to an agent).

Next step: re-review; land after T10 (#884) and #877, #878, #881, #882.

Blockers/questions: none.

Last verification: agent-packs-startup 4/4 (all fail with no reader wired); agent-guide-packs 11/11; restacked run 392 pass;
agent suites 391 pass, 1 skipped (maxWorkers 4); bundle-native-plugins 10/10; fin-node agent-content
pass; cargo test -p fin-plugin-api pass; typecheck, regen clean, gates 62/62.
