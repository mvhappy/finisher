# Roles

A role is an agent's job description: its prompt, the tools it may use, the models it runs on,
its budget, the rules it works under, and the roles it may start as helpers. A pack contributes
roles under the `roles` key, and a session starts one by its qualified id. The schema is Rust
(`crates/fin-plugin-api/src/definitions/role.rs`); [host features](host-features.md) lists its
fields, generated from the same type. The design is [first-class design §3.2](../specs/2026-11-15-plugins-first-class-design.md)
and [agent runtime §6.2](../specs/2026-11-07-sub-project-7-agent-runtime-design.md).

## Declare it

```json
{
  "requires": ["kind:roles"],
  "contributes": { "roles": ["roles/sound-editor.json"] }
}
```

Each entry is a package path to one JSON file, and the file's `name` is the role's local name.
The file holds every field below except `spawn` and `critic`, which are optional:

```json
{
  "name": "sound-editor",
  "title": "Sound editor",
  "prompt": { "text": "You balance dialogue and music …", "skills": ["@finisher/agents:levels-and-loudness"] },
  "modeCeiling": "draft",
  "defaultMode": "plan",
  "models": { "builtin": "anthropic/claude-sonnet-5.5", "claudeCode": "default" },
  "rules": [{ "id": "ask-render", "effect": "ask", "command": "render" }],
  "tools": { "allow": ["fin", "workspace_read", "workspace_list"] },
  "budget": {},
  "spawn": { "roles": ["@finisher/agents:fixer"], "maxChildren": 2 }
}
```

| Field | Meaning |
|---|---|
| `name` | A lower-case name, at most 64 characters (`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`). |
| `title` | What a person reads, 1 to 200 characters. |
| `prompt.text` | The system prompt. `prompt.skills` names `fin guide` topics (see [skills](skills.md)) the role is told about. |
| `modeCeiling`, `defaultMode` | `plan`, `draft` or `auto`. The default is at most the ceiling. |
| `models` | Required object: a model per harness (`builtin`, `claudeCode`, `codex`, `local`); each key optional. |
| `rules` | The `role` rule layer: `{id, effect, command, where?}`. |
| `tools.allow` | At least one of the tool names the host knows (`ROLE_TOOLS`: `fin`, `workspace_read|write|list`, `Read`, `Edit`, `Write`, `Grep`, `Glob`, `Bash`, `WebFetch`, `WebSearch`). |
| `budget` | Limits lower than the server's defaults; `{}` keeps the defaults. |
| `spawn` | The roles a session of this one may start, and at most how many at once (1 to 8). |
| `critic` | Only ever `true`: the role declares itself a critic (below). |

`spawn.roles` and `prompt.skills` take a local name (your own pack's role, or a topic that
comes with the app) or a qualified id such as `@publisher/pack:name`.

## Authority

A role narrows what a session may do and never widens it.

- **The server's rules sit under it.** The `default` rule layer (agent §7.2) binds every agent
  whatever its role, so a rule id that starts `default.` is refused (`reservedId`). A rule may
  not `allow` a scope no session may hold, and may not use `where.costOver`.
- **A role is a critic because it says so.** `critic: true` gives it the critic's branch rule
  and the `by: critic` attribution. Whether its verdict can merge anything is a person's
  record in the review policy, which names the role's id and hash; a pack cannot grant it.
- **The plan shows it.** An install or update plan lists each role's tools, models, budget,
  spawn list, mode ceiling and critic declaration, and an update shows a text diff. Agent-facing
  content is never updated automatically.

## Names

A role's id is `@publisher/pack:name`. A session starts it by that id. A bare name such as
`editor` reaches only a role of a pack that comes with the app; every other pack's role is
reached by its qualified id, so installing your pack never changes what a bare name means. A
bare name nothing reaches is `NAME_UNQUALIFIED`, and its fix lists the qualified ids.

A session records its role's id and hash and keeps the definition it started with, so an update
does not change a running session. If the pack is removed or disabled, the session has no role
and every call it makes is denied.

## Check it

Validation refuses a bad file at install: `PLUGIN_MANIFEST_INVALID {path:
/contributes/roles/<i>, file, reason: role, problems}`, where `problems` names the field and a
stable reason (`aboveCeiling`, `unknownTool`, `reservedId`, `neverSessionScope`, …). Run
`fin-plugin test --profile content` on the folder to check every role, prompt and skill with
the consumer's own parser, the names, the message keys and the scrubber, before you publish.
