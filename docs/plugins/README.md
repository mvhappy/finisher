# Plugins

Finisher treats a plugin as a first-class citizen. Whatever the host does for a bundled plugin
it does for a third-party plugin that declares the same contribution and holds the same grants:
no host code path gives a capability by publisher, id or source. Bundled and third-party
plugins share one manifest, one permission vocabulary, one host API, one protocol and one
validator, and the only differences that are allowed are those of trust (how a pack is
installed, signed and reviewed), never of capability. The principle and its tests are
[first-class design §2](../specs/2026-11-15-plugins-first-class-design.md).

Everything the host offers a plugin is therefore written down once, in `HOST_FEATURES`
(`crates/fin-plugin-api/src/features.rs`), and every row of this handbook is generated from it
together with the doc comments of the types it names, so a feature cannot exist without its
page and a page cannot outlive its feature. A manifest lists the features it relies on in
`requires`. `pnpm regen` writes the page and `pnpm gates` fails when it has drifted.

- [Host features](host-features.md): the contribution kinds the host consumes, the methods it
  serves, the fields a later step added, and the model and wire rows (generated; do not edit).

Author guides for agent-facing content, which a pack contributes and a person approves at install:

- [Roles](roles.md): a job description for an agent: prompt, tools, models, budget, rules.
- [Saved prompts](prompts.md): a template a person starts, with typed parameters.
- [Skills](skills.md): short guides an agent reads with `fin guide`.

## The private-door allow-list

`pnpm gates` refuses any read of a plugin's source, a publisher scope or a plugin id in host
code outside the provenance modules and `scripts/private-door-allow.json` (first-class design
§2.4 gate 3). Three rules keep that file honest:

- **Review.** Every entry names the fc §2.3 row it serves (or `conversion`, or `debt` with the
  task that closes it), and the reviewer checks that the site really is that row. A change to
  the file is reviewed like a licence exception; a site no row covers amends §2.3 first.
- **Re-survey.** A change that moves or adds a site re-runs the survey (`git grep` over the
  gate's rules) instead of trusting the last one, and its PR calls out every entry beyond the
  plan's tables with its rule and row.
- **Counts.** An entry's `sites` bounds the matching lines of its rule in its file: a site may
  move within an allowed file, but a new one never fits, so adding a site means a new reviewed
  entry. An entry that matches nothing is stale and fails.
