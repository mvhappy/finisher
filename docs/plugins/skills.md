# Skills

A skill is a short guide that an agent reads on demand with `fin guide <topic>`. A role's
`prompt.skills` names the topics it is told about, and the model fetches the text it needs. A
pack contributes skills under `skills`; the parser is Rust
(`crates/fin-plugin-api/src/definitions/skill.rs`) and the reader is `apps/finisherd/src/agent/guide.ts`.

## Declare it

```json
{
  "requires": ["kind:skills"],
  "contributes": { "skills": ["skills/reading-a-timeline.md"] }
}
```

A skill file is Markdown with a front matter of exactly these four keys:

```markdown
---
slug: reading-a-timeline
title: Reading a timeline
summary: How to read tracks, clips and gaps before changing anything.
version: 1
---

## When to use it

…
```

- **`slug`**: a lower-case name of at most 64 characters, and the file is named `<slug>.md`.
- **`title`** and **`summary`**: the summary is one line of at most 120 characters. It is what the
  topic list and a role's prompt show.
- **`version`**: a positive integer; raise it when the text changes.
- **The text**: the whole file, front matter included, is at most 1,200 tokens (characters
  divided by four, rounded up). Split a long guide into several skills.

## Names and visibility

A skill's id is `@publisher/pack:slug`, and that id is its topic in `fin guide`. A bare slug
reaches only a skill of a pack that comes with the app, so your pack's `timeline-basics` never
replaces the bundled one. A role may name either spelling in `prompt.skills`.

The topic set is built at each call from the enabled packs. If the pack is later disabled or
removed, a role that named its topic keeps starting: the topic simply drops out of the role's
list and `fin guide` answers `GUIDE_TOPIC_UNKNOWN`. A developer pack's skills are shown to a
person only, never to an agent.

When the host serves a topic it checks the limits again and passes the title, summary and text
through the scrubber that removes host paths and control characters, so write a skill as plain
guidance with no location of your machine in it.

## Check it

A bad file is refused at install: `PLUGIN_MANIFEST_INVALID {path: /contributes/skills/<i>, file,
reason: skill, problems}`; a file not named for its slug is `skillFileName`, and one over 256 KiB
`agentContentSize`. `fin-plugin test --profile content` runs the same parser, checks the names and
scans the text for paths and forbidden characters.
