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

## Reference implementations

Finisher's bundled plugins are the reference implementations of the public contract (first-class
design §7.4). Each lives unpacked under `resources/plugins/bundled/` and has a fork leg in the e2e
suite (`pnpm e2e -- fork`, and `pnpm e2e -- speech` step 9 for `@finisher/speech`), so every
bundled feature has a copyable example in the repository:

- **`@finisher/captions-basic`** (`resources/plugins/bundled/captions-basic/`): content pack
  contributing `captionStyles` (`bold`, `clean`, `punch`); requires `kind:captionStyles`. Fork leg:
  `fin-plugin validate`, `--profile content`, style records and eval plans (`fin look` frames skip
  without a GPU adapter or `FIN_FONT_CACHE`).
- **`@finisher/formats`** (`resources/plugins/bundled/formats/`): content pack contributing
  `formatTemplates` (`social-9x16-1080p`, `master-16x9-1080p`, `master-16x9-2160p`, `av1-web`);
  requires `kind:formatTemplates` and `field:formatTemplates[].video.encoder`. Fork leg: install,
  `fin render --check`, `--list-templates` short-name aliases, and an `av1-web` render when a GPU
  adapter and `FIN_FONT_CACHE` are present (the leg does not run `fin-plugin test --profile`).
- **`@finisher/agents`** (`resources/plugins/bundled/agents/`): content pack contributing seven
  `roles`, the saved prompt `make-shorts` (`prompts`) and twenty `fin guide` `skills`; requires
  `kind:roles`, `kind:prompts` and `kind:skills`. Fork leg: `--profile content`, all 20 `fin guide`
  topics, `make-shorts`, and `fake-claude` editor sessions (editor sessions skip on Windows).
- **`@finisher/speech`** (`resources/plugins/bundled/speech/`): native code plugin over
  `fin-analyze` contributing `analyzers` (`speech`) with declared ONNX `models` and `media:read`;
  requires `kind:analyzers`, `call:media.pcm` and `field:models[].languages`. Fork leg: `speech.mjs`
  step 9 (skipped without `FIN_MODELS_DIR` and an assembled `fin-analyze` binary; `--profile
  analyzer` reports `ANALYZER_NOT_RUN` because the harness has no model store, so the scenario
  itself compares transcripts).

To adapt a bundled content pack (`captions-basic`, `formats`, `agents`) into a third-party plugin,
copy its folder, rewrite its `@finisher/` id (and any intra-pack qualified references such as
`@finisher/agents:<slug>` in role files) to your own publisher scope, then run:

- `fin-plugin validate <dir>`
- `fin-plugin test <dir> --profile content`
- `fin-plugin pack <dir> -o <file.finpkg>`

`@finisher/speech` needs one extra step because the tracked folder holds no `fin-analyze`
executable and its manifest lists all four platforms. Assemble a single-platform copy for the host
platform first:

- `node scripts/bundle-native-plugins.mjs --out <dir>` (builds `fin-analyze` in release mode for
  the host platform and narrows `speech/finisher-plugin.json` to that platform; if you override
  `--platform <platform>`, also pass a matching prebuilt binary with `--exec <fin-analyze>`, because
  without `--exec` the script builds the host binary and copies it into the overridden platform
  path).

Then copy `<dir>/speech`, rewrite its `@finisher/` id to your own publisher scope, and validate and
pack it:

- `fin-plugin validate <copy>`
- `fin-plugin pack <copy> -o <file.finpkg>`

Running `fin-plugin test <copy> --profile analyzer` exits `3` with `PLUGIN_TEST_FAILED`
(`ANALYZER_NOT_RUN`): expected for `@finisher/speech` forks because the plugin declares models and
the test harness has no model store. For a reference model-backed run of the stock bundled pack and
its own `@e2e/speech` fork (not `<copy>`), see `pnpm e2e -- speech` (`scripts/e2e/speech.mjs`,
requires an absolute `FIN_MODELS_DIR`; it skips without one, without ONNX Runtime or without a
plugin sandbox profile on the host).

Running `fin-plugin` directly on any bundled folder is refused because `@finisher` is a reserved
publisher scope (first-class design §2.3). Runnable third-party examples that already use a
non-reserved scope (`@example/`) live under `examples/plugins/` (`ts-tools`, `rust-tools` and
`agent-content`).
