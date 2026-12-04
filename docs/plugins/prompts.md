# Saved prompts

A saved prompt is a template a person starts: it names a role and a mode, and its `{{name}}`
slots are typed parameters. Starting one expands the template into a session of that role with
the expansion as its first message. An agent never starts a saved prompt. A pack contributes
them under `prompts`; the schema is Rust (`crates/fin-plugin-api/src/definitions/saved_prompt.rs`).
The design is [agent runtime §6.4](../specs/2026-11-07-sub-project-7-agent-runtime-design.md).

## Declare it

```json
{
  "requires": ["kind:prompts"],
  "contributes": { "prompts": ["prompts/make-shorts.json"] }
}
```

```json
{
  "name": "make-shorts",
  "title": "Make short clips",
  "role": "clip-finder",
  "mode": "draft",
  "template": "Find the {{count}} strongest short clips in this project and cut each one as its own branch.",
  "params": [{ "name": "count", "type": "int", "min": 1, "max": 20, "default": 5 }]
}
```

| Field | Meaning |
|---|---|
| `name`, `title` | The local name (a lower-case slug of at most 64 characters) and what a person reads. |
| `role` | The local name of the role that runs it: a role of the same pack first, else the role a bare name reaches. |
| `mode` | `plan`, `draft` or `auto`, at most the role's ceiling. |
| `template` | The first message. At most 20,000 characters. |
| `params` | Up to 16 parameters: `int` (optional `min`, `max`), `string`, or `enum` (`values`, up to 32). A parameter with a `default` is optional. |
| `budget` | Optional session limits. |

Templates are data. `{{name}}` must name a declared parameter and nothing else is expanded; any
other `{{` is refused. A template that could expand past the agent's text limit with every slot
at its longest value is refused at install, not at a run.

## Check it at use

A prompt's role and its mode against that role's ceiling are checked when the prompt is listed
and run, because the role may live in another pack. A prompt whose role is missing is listed as
unavailable with `unknownRole`, and one above the ceiling with `aboveCeiling`; nothing else is
affected.

## Names

A pack's prompt runs by its qualified id, `@publisher/pack:name`. Only the prompts of a pack
that comes with the app answer a bare name, and they rank below the owner's own prompts and a
trusted project's. So your pack's `outro` never shadows or replaces anything a person already
calls `outro`.

A session started from a saved prompt records the prompt's id and hash.

## Check it

Install validation reports a bad file as `PLUGIN_MANIFEST_INVALID {path:
/contributes/prompts/<i>, file, reason: prompt, problems}`. `fin-plugin test --profile content`
also checks that the prompt's mode is within its own pack's role ceiling.
