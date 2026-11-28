# Evals

The eval harness's tasks and fixtures (sub-project 7H; spec 7 §14). `pnpm eval` runs them; the
scorers live in `crates/fin-eval` and the runner in `packages/eval` (its commands, the guard and
the report are in `packages/eval/README.md`).

- `evals/fixtures.json`: the fixture manifest, each item with its licence (only permissive ones).
- `evals/tasks/<id>/task.json` and `README.md`: one folder per eval task.

No media is committed. Results are written under `archive/evals/` (git-ignored).

## The tasks today

Ten tasks. Five run on generated media (`["--generate", …]` setup lines, no fixture); four on
real speech from permissively licensed corpora (`evals/fixtures.json`), with `needs: ["8C"]`;
and `caption-too-long` on the LibriSpeech chapter with mechanical captions and a pinned font:

| id | kind | catches |
|---|---|---|
| `title-card` | structure | creating a graphic item at an exact time and setting its text exactly |
| `crossfade-all` | structure | applying one edit to every match instead of only the first one |
| `reframe-9x16` | structure | creating a timeline in another format without disturbing the original |
| `mute-range` | structure | changing an audio parameter over an exact time range and nothing else |
| `undo-wrong-edit` | recovery | reading the history and taking back one earlier edit while keeping the edits made after it |
| `libri-keep-passage` | speech | trimming a recording to a passage named by its words, at the passage's edges |
| `mls-es-two-takes` | speech | choosing between two takes of the same line, in a language other than English |
| `ami-fillers` | speech | making many small cuts in a conversation without losing the words around them |
| `ami-one-speaker` | speech | selecting by who is speaking, across a conversation of several voices |
| `caption-too-long` | recovery | recovering from a refused edit, a caption too long for its block, by splitting it |

8C is met (`MET_NEEDS` in `packages/eval/src/drive.ts`), so the speech tasks run. `ami-one-speaker`
also needs `speakerLabels` (who said each word, in fin's own transcript; 8C v1 has no diarization),
a need the harness knows but does not meet, so it is `skipped: needs speakerLabels` in runs and in
`pnpm eval check` until speaker detection exists; its oracle and null solution are proven by
`packages/eval/src/speech-tasks.test.ts` with the need taken as met. A need the server does not
meet skips a task, never fails it.

## Writing a task

A task is data: `evals/tasks/<id>/task.json` (version 1; the schema is `crates/fin-eval/src/task.rs`,
and `packages/eval/src/generated/eval-types.ts` is generated from it, never edited). The folder
name is the task's `id` (`[a-z0-9-]`, at most 64). Unknown keys are refused. Read an existing task
(`evals/tasks/undo-wrong-edit/` is the fullest) before writing one.

| key | what it holds |
|---|---|
| `v` | `1` |
| `id`, `title` | the folder's name; a short title |
| `kind` | `speech`, `structure` or `recovery` |
| `catches` | one sentence: the failure mode this task exists to catch (the rule below) |
| `brief` | what the agent is told, as a user would say it |
| `fixtures` | `[{ref, as}]`: manifest items (`evals/fixtures.json`) copied into the project under the name `as`; empty for generated media |
| `setup` | `fin` argv lines run, in order, on a fresh project; each must exit 0 |
| `mode`, `role` | the session's mode and role (`draft`, `editor` in the five tasks) |
| `budget` | `{tokens?, moneyMicros?, wallMs?, modelCallsPerRun?, toolCallsPerRun?}`; the runner clamps it (see the guard in `packages/eval/README.md`) |
| `approvals` | `deny` (an approval card that opens is denied and counted) or `allowRules` |
| `words?` | `{source: fixture, fixture}`: the word table speech checks read (a table from the project's own 8C transcript, `source: transcript`, is not built) |
| `checks` | `[{id, required, pred}]`; ids unique, at least one `required` |
| `reference?` | a file inside the task's folder (mechanical references only) |
| `needs` | what the task waits for (`8C`, `speakerLabels`); an unmet need skips the task |
| `fonts?` | font catalog entries (`crates/fin-fonts/catalog/catalog.json` ids, `["inter"]`) the task's captions are measured with (below) |
| `oracle` | the scripted solution, `fin` argv lines |

**Setup lines.** Each line is `fin`'s argv, run as the eval server's `local` principal. Two
runner-only prefixes exist (`packages/eval/src/setup.ts`, `media.ts`):

- `["--generate", "<kind>", "<path>"]` writes a deterministic media file into the project first:
  `mp4:<s>` (320×180, 30 fps, stereo AAC), `wav:<s>` (48 kHz stereo; `<s>` is 1 to 120),
  `dotlottie`, `png`. Later lines import it, for instance `["asset", "add", "<path>"]`. It needs
  fin-node's test-hooks build: `pnpm --filter @finisher/fin-node build:test`.
- `["--label", "<name>", <fin argv…>]` names the transaction that line commits (a check such as
  `matchesReplay` refers to it).
- `<tag>` in any string stands for the project's id tag: ids are minted as `<kind><n>_<tag>`
  (`a1_<tag>`, `c3_<tag>`), so a task writes them with the placeholder. The word table and the
  reference take the key's tag the same way, so both name assets as `a1_<tag>`.

**Fonts.** The eval server never fetches a font (`FIN_FONTS_OFFLINE=1`), and a caption without
its font's bytes is unmeasured: it is never refused `CAPTION_OVERFLOW` and fails `noOverflow`
closed. A task that measures captions names catalog entries in `fonts`. Each entry's files are
pinned by the font catalog (SHA-256, size, upstream URLs at pinned commits, a licence from the
catalog's own allow-list), fetched into the fixture cache at `<cache>/fonts/<sha256>` with `pnpm
eval fixtures font <entry>` (hash-checked), and copied by the runner into the eval server's font
cache before the server starts (`packages/eval/src/fonts.ts`). A font file missing from the cache,
or one whose SHA-256 is not the pinned one, skips the task (`skipped: font <entry>`), as a missing
fixture does. The fonts are copied once per server boot. `check` refuses an entry the
catalog does not have.

**Checks.** `pred` is one of a closed set (`type` in camelCase): `itemCount`, `itemAt`,
`duration`, `timelineFormat`, `transitionAll`, `captionCoverage`, `captionText`, `textEquals`,
`gainBelow` (over the final snapshot); `wordsKept`, `wordsDropped`, `noFiller`, `speakerKept`
(over the word table); `noOverflow`, `unchangedExcept`, `onlyUndone`, `matchesReplay` (over
inputs the runner records beside the snapshot). Every field is in `task.rs`'s `Pred`. A check
that no predicate can express is added to `crates/fin-eval/src/checks*.rs` with tests, never in a
task file. Checks read state, not the agent's words: a task is scored on what the session
branch holds at the end.

Two things to know when choosing checks:

- A check that only asks for the wanted change passes for an agent that also broke something
  else. Pair it with `unchangedExcept {kinds}` (`crossfade-all`, `mute-range` and `reframe-9x16` do)
  so a collateral edit fails.
- `onlyUndone` is in the set but no task uses it: `fin undo` takes back only the session's own
  edits, so no session can undo a setup edit. Score the final state with `matchesReplay
  {without: <label>}` instead (exactly one setup line carries that label).

### The `catches` rule

`catches` is one non-blank sentence naming the failure mode the task exists to catch, and **no two
tasks may name the same one** (compared after case and punctuation are folded away;
`pnpm eval check` fails on a duplicate). The report prints it beside a failure, so it should
say what went wrong in general terms ("applying one edit to every match instead of only the
first one"), not restate the brief. A new task that catches an old failure mode belongs in the
old task's checks.

### The oracle and the null solution

Every task has both, and `pnpm eval check` proves them at no cost:

- the **oracle** is a scripted solution (`oracle`, `fin` argv lines). Run through the `fake`
  harness it must pass **every required check** (and word keep F1 = 1.0 when the task has a
  `reference`). This proves the task solvable and its checks satisfiable.
- the **null solution** is no edits at all (`--cli fake:null`). It must fail **at least one
  required check**. This proves the checks discriminate: a check set the null passes catches
  nothing.

```sh
pnpm eval check                 # every task under evals/tasks/
pnpm eval check --task <id>     # one task, repeatable
```

`check` also runs `fin-eval check-task` (schema and the format's rules), the kit's own rules (the
`id` is the folder's; a `reference` is inside the task's folder; every `needs` and every
`--generate` kind is one the harness knows; `catches` is unique) and the fixture gate
(`scripts/check-eval-fixtures.mjs`). It exits 0 when every task passes, 1 when one fails and 2
on bad usage. A task whose `needs` are unmet or whose fixture is not in the cache is reported
as skipped (unproven, not failed). It needs the `fin` and `fin-eval` binaries
(`cargo build --release -p fin -p fin-eval`, found under `target/`) and fin-node's test-hooks
build.

### The task's README

Each task folder has a `README.md` saying what the task wants, its `catches` line, the setup, why
each check is there, and the oracle and null result. Start from `evals/tasks/undo-wrong-edit/README.md`.
A corpus quotation in a brief is attributed there (below).

## Fixtures, licence and attribution

Real media is named by hash in `evals/fixtures.json` (`{v: 1, items: […]}`) and never committed:
the files live in the local cache `FIN_MEDIA_FIXTURES` (there is no default; a cache inside the
work tree is refused unless under `archive/`). An item is `{id, source, release, file, sha256,
bytes, licence, licenceUrl, licenceReadAt, attribution, url? | derived?, segment?}`:

- `licence` is an SPDX id from `CC0-1.0`, `CC-BY-2.5`, `CC-BY-3.0`, `CC-BY-4.0`,
  `LicenseRef-PublicDomain`. **Any non-commercial, no-derivatives or share-alike term fails the
  gate**, in the id, the licence URL or spelled out. This follows AGENTS.md: evaluation data is
  permissively licensed too.
- `licenceUrl` and `licenceReadAt` record where and when the licence was read; read it again at
  every pin, from the exact release. A licence that cannot be read keeps the source out.
- `attribution` is required. When a task's brief or `README.md` quotes corpus text, the
  quotation keeps its licence: the README names the source and licence and says what was changed.
- `url` items are fetched. With `member: {path, within}`, the item is one file inside the
  `.tar.gz` or `.zip` at `url`: a `.tar.gz` is streamed and the read stops after the last member
  wanted (members of one archive are read in one pass), a `.zip` is downloaded whole into a stage
  and only the member kept. A read stops at the largest `within` of the members it serves, and
  each member is held to its own: in a `.tar.gz` it must be complete before `within` bytes are
  read (checked when it is written, with 256 KiB of read-ahead allowed), in a `.zip` the whole
  download must fit its `within`. So a corpus of many gigabytes is never pulled for a few files.
  Pick `within` from where the member ends in the archive, with a margin. A member is never
  unpacked past its pinned `bytes`.
- `derived` items are rebuilt from other items by a recorded recipe (`scripts/fixture-recipes.mjs`)
  and checked by hash:
  - `segment`: `[startUs, endUs)` of one WAV, the item's `segment`.
  - `concat`: WAV or FLAC utterances of one format joined into one WAV (FLAC decoded by
    `scripts/flac.mjs`, which checks its CRCs and its MD5).
  - `amiWords`: AMI words XML, one source per speaker (`speakers` maps each source to its name),
    into a word table for `asset`; with a `segment`, only the words inside it, shifted to its
    start (a word across an edge is refused, so pick edges in a pause); `fillers` lists the words
    marked as fillers.
  - `utterances`: a corpus transcript (`transcript`, one of the sources) and its utterances'
    audio (WAV, FLAC or Ogg Opus, each file named by its utterance id) into a table of one row
    per utterance: laid end to end on one `asset` as `concat` lays them, or each on its own
    asset of `assets` from 0. Use it where the corpus has utterance times only (LibriSpeech,
    MLS): the rows are utterances, so quotes and the reference fall on utterance edges.
  - `srt`: a word table (one source) into SubRip, one cue per row at its exact span (on the
    millisecond grid) with its text, for `fin caption import --srt`.
  A derived item's error names the hash and size it got, which is how a new one is pinned.
- Every `fixtures[].ref` of a task must be in the manifest, and no media or corpus file may sit
  in a tracked path. The one exception is the codec conformance vectors in
  `crates/fin-codecs/tests/data/vp9/` (AGENTS.md).

```sh
pnpm eval fixtures fetch <id>    # download a url item into the cache, hash-checked
pnpm eval fixtures derive <id>   # rebuild a derived item from its sources
pnpm eval fixtures path <id>     # print where it is in the cache
pnpm eval fixtures font <entry>  # download a font catalog entry's files into <cache>/fonts/
node scripts/check-eval-fixtures.mjs    # the gate (also part of pnpm gates)
```

A task whose fixture is not in the cache is `skipped: fixture <id>`, never a failure. Film
excerpts are cut by the task's setup (a clip placed over the range), not by a derived video
file. Keep the picked tasks' references mechanical (corpus utterance boundaries, AMI word
times): there are no hand-made reference edits.
