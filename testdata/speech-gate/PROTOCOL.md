# Speech gate reference set: protocol

**Revision 1, 2026-11-27; amended 2026-11-28.** Sub-project 8C, Task 23 (Decision 24; owner question 1 (b), 2026-11-15). This protocol is fixed **before any label exists**, and nothing in it changes once a label has been produced. A change needs a new revision, which draws a fresh `gate` half of new clips and re-runs the selection and the gate (revision 2 below is the one exception, made before any scoring).

**Amendment, 2026-11-28 (Task 24, owner decision).** Still Revision 1, amended before any label existed: §1 records the MUSAN licence reading, §9 states how the music and clip lengths are taken, and `clips.json` gains §9's music copies. The directory's content changed, so §6's 7-day clock counts again from the first first-parent integration commit that contains this content.

**Revision 2, 2026-11-28** (owner decision, #815, #847): **labels are MFA-seeded and owner-corrected.** The labelling page opens a clip that has no saved label with the word times of a Montreal Forced Aligner run as its starting marks, shown as pre-filled. The owner moves, accepts or skips each word and saves. The seeds, their models and the command are in `seeds/` (§4). Revision 2 changes only how a label starts. It keeps the draw, the clips, the rules and the scoring of revision 1. The fresh-draw rule exists so that a protocol cannot be tuned to results already seen, and no gate run has scored any label, so keeping the draw does not touch that purpose (owner decision via the coordinator, 2026-11-28, option A). It restarts the 7-day freeze (§6). Labels saved before it started blank, and record that (`seed: null`).

**What this costs (stated before any scoring).** A seeded label leans toward MFA's conventions wherever the owner accepts a mark without moving it. The end-rule candidate trained on MFA references (`boundary-end-v1`, §7, candidates 3 and 4) is therefore favoured over the raw end and its fixed offsets, and the starts' retrained correction is favoured the same way. The seeds come from MFA's own pretrained models, not from the project's own MFA models that made `boundary-end-v1`'s training references. That lessens this bias but does not remove it, since both follow MFA's conventions. The result reports the bias (§7). For the same reason, the owner-vs-MFA offset of §7 is measured against the Task 24 MFA references, not the seeds. It still shrinks wherever the owner kept a seeded mark, since both come from MFA, so it is no longer an independent check on the labeller.

From here on, any change made after a gate run has scored a revision needs a new revision with a fresh `gate` draw (§6).

The rules are carried out by `scripts/speech-labels.mjs`, and its tests pin them. If this text and that code ever disagree, this text governs, and the code is fixed.

## 1. Sources

All evaluation data is permissive. No NC, ND or SA file enters any list. The pins (archive URLs, SHA-256, release dates and licences as read) are in `corpora.json`.

| Language | Corpus and split | Licence | Notes |
|---|---|---|---|
| en | LibriSpeech test-clean, test-other (OpenSLR 12) | CC BY 4.0 | FLAC, 16 kHz |
| de, es, fr | Multilingual LibriSpeech test (OpenSLR 94) | CC BY 4.0 | Opus archives: only they carry a pinned size. Their SHA-256 was recorded on the first fetch, after the publisher's MD5 matched. |
| pt | MLS Portuguese test, plus Common Voice 27.0 pt test | CC BY 4.0; CC0 | MLS pt test has only 10 speakers, so it cannot meet §3 alone. Coverage of pt-BR speakers is **not established**: neither corpus gives a usable accent label. |
| uk | Common Voice 27.0 uk test | CC0 | |

- **Common Voice** must be downloaded by the owner. It needs an account on the Mozilla Data Collective, under terms that forbid trying to identify speakers. The owner imports the archive with `node scripts/speech-fixtures.mjs import common-voice <file>`, which accepts it only if its SHA-256 matches the pin. uk and pt are drawn after that import, by the same rule and seed as every other language. The draw is deterministic, so it does not matter who runs it.
- **MUSAN (OpenSLR 17)** is used only for the music condition (§9). Its music files carry their own licences, set per directory in each LICENSE file. A file is used only if its licence is public domain, CC0 or CC BY (any version); NC, ND and SA files are excluded. Task 24 read every music directory's LICENSE (2026-11-27): 327 of the 660 music files pass (54 public domain, 4 CC BY 4.0, 188 CC BY 3.0, 81 CC BY with no version stated, in FMA's wording). `corpora.json` lists each with its licence, licence text, credit and source, and pins `musan.tar.gz` by SHA-256 (first fetch; OpenSLR publishes no checksum).
- **The text and the times have different owners.** The reference text comes from the corpora and keeps their attribution. The times are the owner's own work, given to the project under CC0. Both facts are stated in `DATA_CARD.md` (23b).
- **No audio is committed.** `clips.json` lists clip references only: corpus, archive, member path, SHA-256, size, speaker and reference text. `node scripts/speech-fixtures.mjs --clips <lang>` fetches the audio by hash into the local cache.
- **Excluded from every draw:** every clip in `testdata/speech-fixtures.json`. Those are the unit and e2e clips, and developers see the model's output on them.

## 2. Words, seed, key

- **Word.** A word is a whitespace-separated token of the NFC-normalised reference text that contains at least one letter or digit (`\p{L}` or `\p{N}`). Punctuation-only tokens, such as Common Voice's dashes, are not words. `text` is kept verbatim. `words` is the count.
- **Seed:** `finisher-8c-speech-gate-1`.
- **Key:** key(x) = SHA-256(seed ‖ 0x00 ‖ lang ‖ 0x00 ‖ x), as lower-case hex, compared as a string.
- **Bootstrap** (Task 25): seed `finisher-8c-speech-gate-1/bootstrap`, 10,000 resamples of a half's S speakers (sorted by key). Resample i (0 … 9,999) takes S speakers with replacement; its j-th speaker (0 … S − 1) is speaker number key′(`i:j`) mod S, where key′ is the key under the bootstrap seed, read as a big-endian integer. Each resample's hit rate pools the words of the speakers it took. The interval is the 250th and the 9,750th of the 10,000 rates in ascending order, counting from 1.

## 3. The draw and the split (review S5)

1. **Candidates.** A candidate is a test-split utterance of LibriSpeech or MLS that lasts **8,000–20,000 ms inclusive**, taken whole and never cut. Its length comes from FLAC STREAMINFO, or from the last Ogg granule minus the Opus pre-skip. Common Voice clips are taken whole, whatever their length, if they hold **at least 3 words**. A candidate must have at least one word and must not be a fixture clip.
2. **Strata.**
   - en: LibriSpeech test-clean, then test-other.
   - pt: MLS, then Common Voice.
   - Every other language has one stratum.

   None of these corpora labels background noise, so Decision 24's "≥ 20 % under some background noise where the corpus has it" **does not apply**. The noise condition is the MUSAN music copies (§9). For en, the test-other stratum gives a harder-speech share, and the tests assert it is at least 20 % of en words. That share is not a noise condition.
3. **Speakers.** A speaker is `corpus:speaker`. For LibriSpeech and MLS the speaker is the corpus's speaker id. For Common Voice it is `cv:` followed by the first 16 hex digits of SHA-256(UTF-8 `client_id`): unsalted, but not the dataset's id. Within each stratum, speakers are sorted by key(speaker) and **dealt alternately** to `select` and `gate`, starting with `select`. No speaker is ever in both halves.
4. **Queues.** Each half has a queue built in rounds 0, 1 and 2, so a speaker gives at most **3 clips**. In each round, the queue takes the half's speakers in order, interleaving the strata's key-ordered lists (a0, b0, a1, b1, …; when one list runs out, the other continues). From each speaker it takes their r-th clip in key(clip id) order.
5. **Fill.** While either half holds fewer than **300 words**, the next queued clip goes to the half with fewer words. A tie goes to `select`. A half whose queue runs out stops, and its shortfall is recorded.
6. **Reserves.** After the fill, each half's next **R** queued clips are listed as `role: reserve`, in queue order. R = floor(0.2 × the language's drawn clips).
7. **Shortfalls** are recorded in `clips.json` and never redrawn. A shortfall is any of: fewer than 12 speakers in a language, fewer than 6 in a half, fewer than 300 words in a half, or fewer than R reserves.

The result is about 600 words per language: about 25 segments for LibriSpeech and MLS, about 50–60 clips for Common Voice. `clips.json` records each clip as `{id, corpus, archive, file, sha256, bytes, speaker, durationMs, words, text, half, role, order, stratum?}`. The `order` field is the draw order.

## 4. Labelling

- **One labeller, who is also the owner**, labels each clip once. There is no double labelling and **no agreement measure** (owner question 1 (b)).
- `LABELLING.md` gives the conventions:
  - start = first audible energy of the word's first phone;
  - end = last audible energy of its last phone;
  - mark a word `skip` rather than guess, with a reason: `overlap`, `noise`, `inaudible` or `other`. A skipped word has no times.
- **What the tool shows.** The labelling tool (`scripts/speech-label/`) shows the audio, the reference words in order and, from revision 2, the clip's MFA seed as pre-filled starting marks. It shows no output of the system the gate judges: no transcript, alignment or correction made by Finisher's speech pipeline. It never shows the half. Clips come in key(`order:` ‖ clip id) order.
- **Seeds (revision 2).** `seeds/<lang>/<clip>.json` holds one seed per clip, draws and reserves alike: `{clip, source, words: [{text, startMs, endMs} | {text}]}`, one entry per reference word, in order, with no overlap and inside the clip. `source` names the aligner and the acoustic model, for example `mfa-3.4.4/english_mfa-v3.1.0`. A word MFA could not align cleanly has no times and is left for the owner. That covers MFA's `<unk>`, a word it dropped, one it merged with a neighbour, and a clip it could not align. `seeds/MODELS.json` pins each language's acoustic model, dictionaries and G2P model (URL, SHA-256, size, release date, licence CC BY 4.0) and the command. `scripts/speech-seeds.mjs build` writes the seeds from MFA's output, and `check` validates them. A seed is never a label: it has no labeller, no skip and no reason, it is never scored, and the tool never writes it over a saved label or a draft.
- **Label file.** Each label is saved to `labels/<lang>/<clip>.json` as `{clip, words: [{text, startMs, endMs} | {text, skip: true, reason}], labeller: "owner", tool, toolVersion, date, seed}`. `seed` is the `source` of the seed the label started from, or `null` when it started blank (revision 2). It is saved only through the schema check: one entry per reference word, in order; no overlap; inside the clip.

## 5. The skip rule, replacements, the minimum retained

Decision 24 pre-registers these rules.

- **Excluded clips.** A clip is judged once every word is timed or skipped. It is **excluded** when strictly more than 10 % of its words are skipped. It is then **replaced by the next reserve of its half** in queue order. A replacement that is itself excluded is replaced the same way.
- **Minimum retained.** Once every clip of a half is labelled, the half must keep at least **270 retained words** (words not skipped, in clips not excluded) and **6 speakers**. If it keeps fewer, the next reserve of that half is added (`why: minimum`).
- **Limit.** Replacements of both kinds, including those of excluded reserves, count against one limit per language: **floor(0.2 × drawn clips)**. If the rules would need more than that, the language is recorded **not measurable**. It is not redrawn further, and it cannot pass the gate under this revision.
- **Order of the rules.** The exclusions are applied first, in both halves, until none is left to judge. Only then is the minimum rule applied. The two steps repeat until nothing changes. The minimum rule of one half therefore never spends the limit before the other half's exclusions.
- **A judgement is final once its replacement is labelled.** The tool refuses a re-save of a clip that would drop an already-labelled clip out of the set.
- **Past the limit,** every labelled clip is still judged, and every exclusion is recorded, even though no further reserve is called up.
- **Reserves come in queue order.** A reserve becomes labelable only when the rules call it up, strictly in queue order. The tool refuses to save a label for a reserve that has not been called up.
- **Nothing is removed from `clips.json`.** The original draw, every reserve, every exclusion `{clip, reason, skipped, words}` and every replacement `{for, by, why}` stay in it. `speech-labels.mjs check --record` (23b) writes the exclusions and replacements, and only from a complete, valid set of labels. It is idempotent and never deletes an entry or a label file. `check` reports any recorded entry that the labels do not produce.
- **Skipped words** are excluded from the hit rate and reported (§7).

## 6. Freeze and append-only

- The gate runs only on a state of this directory's content (`PROTOCOL.md`, `clips.json`, `labels/`, `seeds/`) that reached the integration branch **at least 7 days earlier**. The date counted is the date of the first first-parent integration commit that contains it (Task 1).
- Once a gate run has scored a state, its labels are **append-only**. A correction needs a new revision with a fresh `gate` draw of new clips.

## 7. Candidates, selection and metrics

These are the Task 25 rules, fixed here before any scoring.

- **Gate window:** predicted − label ∈ **[−125, +45] ms**, for word starts and for word ends (arch §27.4).
- **End-rule candidates** (pre-registered; nothing is added after scoring):
  1. the raw CTC span end (`raw`);
  2. the raw end with a fixed offset of −40 … +40 ms, in 10 ms steps;
  3. the end corrector retrained in Task 24 (`boundary-end-v1.bin`), trained with the gate window on ends as its objective;
  4. that corrector with a fixed offset of −20 … +20 ms, in 10 ms steps.

  The spike's own corrector is not a candidate.
- **Selection.** For each language, the chosen end rule is the candidate with the best `select`-half hit rate on ends. The hit rate is the one that excludes skipped words.
- **Ties** go to the simpler rule: the earlier family in the list above, then the smaller |offset|, then the negative offset. The window is wider on the early side. Starts use Task 24's retrained start correction.
- **The gate** runs once on the `gate` half, with the chosen rule. A language passes when its point estimate is **≥ 95 %** of starts and ≥ 95 % of ends (pl §8.3). English must pass for 8C to merge, and a failing language is unsupported (Decision 24).
- **Recorded per language,** for starts and for ends:
  - `n`, with the unique words, clips and speakers behind it;
  - the hit rate;
  - its **Wilson 95 % interval, labelled nominal**: it assumes independent words and covers neither speaker clustering nor the single labeller's systematic error;
  - a **speaker-level bootstrap 95 % interval**, using the seed in §2;
  - the hit rate with skipped words counted as misses, beside the one that excludes them;
  - the excluded and replaced clips, with reasons;
  - the owner-vs-MFA mean and median signed offset (a bias check on the single labeller, recorded, not gated);
  - p95 against MFA (tracked);
  - WER (tracked);
  - the commit and the models;
  - the seeding (revision 2): the share of labels that started from a seed, and, over their timed words that the owner did not skip, the share whose start and end both stay within 10 ms of the seed, counting starts and ends separately and both together. Words the owner skipped are counted on their own. The result states that seeded labels favour the MFA-trained candidates (`boundary-end-v1` and the retrained start correction).
- **Expected precision.** At a 95 % hit rate, the half-width over the whole 600 words is about ±1.74 points. Over the ≈ 300-word `gate` half, the Wilson interval is about [91.9, 97.0] %.

## 8. What is recorded

- `clips.json`: the draw, reserves, shortfalls, exclusions, replacements, and not-measurable status.
- `labels/`: the owner's labels.
- `seeds/`: the MFA seeds the labels started from, and their pins (revision 2).
- `DATA_CARD.md` (23b): corpora, releases, licences, the labeller (the owner, CC0 to the project), the tool commit, dates, and word counts per language and half.
- `testdata/speech-gate-results/RESULTS.md` (Task 25): everything in §7.

## 9. The music condition

The MUSAN copies are filled by Task 24 mechanically, by this rule. They add no labelling.

- **Which clips:** every clip in a language's final set gets one copy. The final set is the drawn clips plus the replacements called up, minus the excluded clips.
- **Music list:** every MUSAN music file, from all directories, that passes §1's licence filter, sorted by path. Task 24 may not sub-select.
- **File:** list[key(`music:` ‖ clip id) mod N], with the key read as a big-endian integer.
- **Excerpt:** starts at sample key(`offset:` ‖ clip id) mod (M − C + 1), where M is the music's length and C the clip's, both in samples at 16 kHz mono. M is the file's `samples` in `corpora.json`; C is the clip's `durationMs` × 16, rounded up. The mixer clamps the music excerpt to M and to the clip's decoded length. If the chosen file is shorter than the clip (M < C), the next file of the sorted list is taken instead, cyclically.
- **Decoding:** speech and music are both decoded to mono and resampled to 16 kHz f32 by the product's own PCM feed (fin-media's `pcm16m`, which `media.pcm` serves to analyzers). The analyzer therefore hears what the gate scores, MLS Opus at 48 kHz included.
- **Level:** **10 dB SNR**, as the mean-square of the speech over the whole clip against the mean-square of the music excerpt. If the mix peaks above 0.99, the whole mix is scaled down.
- **Labels:** a copy inherits its clean clip's labels. Copies are scored as a separate condition and never pooled into `n`.

`clips.json` lists them as `musicCopies: [{clip, musanFile, snrDb, seed}]`: by language, in `clips.json`'s order, then `select` before `gate`, each half in draw order (§3's `order`), with its replacements after, in the order they were called up. `node scripts/speech-labels.mjs music` writes the list from `clips.json`, the labels and `corpora.json`. `check` refuses a list that is not the rule's, so an exclusion or a replacement that changes the final set means running `music` again.
