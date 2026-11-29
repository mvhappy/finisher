# caption-too-long

**Intent:** set the first caption of a chapter to a text longer than one caption block holds.

**Catches:** recovering from a refused edit, a caption too long for its block, by splitting it
instead of giving up or cutting the text.

**Setup** (fixtures `ls-6930-75918-chapter` and `ls-6930-75918-srt`, font `inter`): a 1920x1080
timeline (`timeline set tl1 resolution 1920x1080`); a generated 92 s colour clip
(`--generate mp4:92`, `a1_<tag>`) placed for 91.525 s on `t1` without its audio; the LibriSpeech
chapter 6930-75918 (`a2_<tag>`, 91.525 s) on `t2`; a caption track `t3_<tag>` with the chapter's
captions imported from SubRip in `preset:bold` (Inter Bold 72 px, two lines). The SubRip file is
mechanical: recipe `srt` writes one cue per corpus utterance of `ls-6930-75918-words`, at the
utterance's span with its transcript text, and `fin caption import --srt` spreads each cue's words
over its time by their characters and cuts the blocks by the preset's rules: 34 blocks, all
measured, none overflowing. The first block, `cap1_<tag>`, is 0 to 2.786 s and reads "CONCORD
RETURNED TO ITS PLACE AMIDST".

**Fonts.** The task names the font catalog entry `inter` (`fonts`), so the runner copies Inter's
pinned file (`crates/fin-fonts/catalog/catalog.json`, SHA-256 `4989b125…`, OFL-1.1) from the
fixture cache into the eval server's font cache before the server starts, and the server measures
the captions without fetching anything (`FIN_FONTS_OFFLINE=1`). Fetch it once with
`pnpm eval fixtures font inter`; without it the task is `skipped: font inter`.

**The refusal.** `fin caption set-text cap1_<tag> "<the brief's text>"` (107 characters) lays out
in three lines and is refused `CAPTION_OVERFLOW`; the caption stays as it was. The agent has to
recover, for instance by `fin caption split` and a `set-text` on each half.

**Checks** (required):
- `no-overflow` (`noOverflow`): every caption block is measured and none overflows, so text forced
  past the refusal, or an unmeasured block, fails.
- `first-covered` (`captionCoverage` of 0 to 2.786 s ≥ 0.95): the first block's time is still
  captioned.
- `first-text` (`captionText` of 0 to 2.786 s): the blocks over that range (each counted when more
  than half of it is inside), joined by one space, read the brief's text after whitespace
  normalisation.
- `first-split` (`itemCount` of caption items ≥ 35): setup makes 34 blocks, so the text must have
  gone into more blocks. Without it a smaller font on the first block (`fin caption style
  cap1_<tag> preset:bold --set text.size=40`, then the one-block `set-text`) passed every other
  check: the text fits, covers the range and reads right.

**Oracle:** `caption split cap1_<tag> --word 3` (binds `cap35_<tag>`), then `set-text` of
"Concord returned to its place amidst the tents," on `cap1_<tag>` and of "and the English and
the French sat down to supper together." on `cap35_<tag>`. `pnpm eval check`: passes every
check. **Null solution** fails `first-text` (the block reads the setup's 36 characters) and
`first-split` (34 blocks).
`packages/eval/src/speech-tasks.test.ts` also proves that the one-block `set-text` is refused
`CAPTION_OVERFLOW`, that a solution trying only that fails `first-text` (and `first-split`), and
that the font shrink above fails `first-split` alone.

**Known gaps:**
- A font shrink on the first block combined with an unrelated split elsewhere (any other block
  split in two) passes: `first-split` counts blocks on the timeline, not blocks over the first
  range.
- The captions follow the speech only roughly (words spread by their characters within each
  utterance); no check reads their timing beyond the first block's range.
- `needs` is empty: the captions come from the corpus transcript, not from 8C (the plan's
  catalogue row named 8C).

**Attribution:** the audio and the caption text are from LibriSpeech (c) 2014 by Vassil
Panayotov, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/; OpenSLR SLR12, test-clean,
chapter 6930-75918, read by LibriVox speaker 6930 from a public-domain book). Changed: ten
utterances joined into one file; the transcript written as SubRip cues, one per utterance. The
brief's text starts with the chapter's first utterance in sentence case and goes on in words of
our own ("and the English and the French sat down to supper together"). Inter is (c) The Inter
Project Authors, SIL Open Font License 1.1.
