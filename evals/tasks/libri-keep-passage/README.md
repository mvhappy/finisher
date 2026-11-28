# libri-keep-passage

**Intent:** cut a reading down to one passage the user names by its first and last words.

**Catches:** trimming a recording to a passage named by its words, at the passage's edges.

**Setup** (fixture `ls-6930-75918-chapter`): one 91.525 s WAV, the first ten utterances
(`6930-75918-0000` to `-0009`) of LibriSpeech test-clean chapter 6930-75918 joined end to end
(recipe `concat`, from the FLAC members of the pinned archive), as `a1_<tag>`, placed whole as
`c1_<tag>` on `t2`. The passage is utterances 0005 to 0007, 57.135 s to 79.460 s (22.325 s).

**Brief:** it quotes the passage's first words and its last words, as a user would, and says to
cut everything before and after it. It does not say where the passage is.

**Word table** (`ls-6930-75918-words`, recipe `utterances`): one row per utterance with the
corpus transcript's text and the utterance's exact span in the joined file (from the FLAC sample
counts). The rows are utterances, not words: LibriSpeech has no word times, and the passage
starts and ends on utterance edges, so the checks need no finer grain.

**Reference** (`reference.json`, mechanical): keep `[57.135 s, 79.460 s)` of `a1_<tag>`, the
three utterances' spans.

**Checks** (all required):
- `passage-kept` (`wordsKept`, the three utterances' text): the whole passage plays.
- `before-dropped`, `after-dropped` (`wordsDropped`, utterances 0004 and 0008): the utterances
  right next to the passage are gone, so a cut that misses an edge by a sentence fails.
- `first-dropped`, `last-dropped` (`wordsDropped`, utterances 0000 and 0009).
- `passage-length` (`duration` 22.325 s ± 1 s): no gap or leftover of any length, which the
  utterance-grain checks would not see.

**Oracle:** delete `c1_<tag>` and place the passage's source range `57.135s`, `22.325s` on `t2`.
`pnpm eval check`: passes every check, word keep F1 1. **Null solution** fails every
`wordsDropped` check and the length.

**Known gaps:**

- A passage shifted by up to about 2.4 s, or an edge about 1 s off, passes. The rows are whole
  utterances, and an utterance counts as kept from half its span. A window shifted late keeps
  every check until it covers half of utterance 0008 (4.785 s), so up to 2.39 s; shifted early,
  it passes while it still covers half of 0007 (3.315 s), so up to 1.66 s. `passage-length`
  (± 1 s) bounds only the window's length, not where it sits.
- A stray piece of a neighbouring utterance passes while it stays under half that utterance and
  within the 1 s length tolerance.
- The agent works from its own 8C transcript, whose word times are not this table's; the table
  only scores.

**Attribution:** the audio and the quoted text are from LibriSpeech (c) 2014 by Vassil Panayotov,
CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/; OpenSLR SLR12, test-clean, chapter
6930-75918, read by LibriVox speaker 6930 from a public-domain book). Changed: ten utterances
joined into one file; the brief quotes the transcript in sentence case.
