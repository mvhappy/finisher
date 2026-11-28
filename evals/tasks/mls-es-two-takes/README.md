# mls-es-two-takes

**Intent:** of a line recorded twice, keep the second take and drop the first, in Spanish.

**Catches:** choosing between two takes of the same line, in a language other than English.

**Setup** (three fixtures from the MLS Spanish dev split, Ogg Opus as the corpus ships them):
`take-1.opus` (`11670_10604_000048`, 17.14 s), `line.opus` (`11670_10604_000137`, 19.94 s) and
`take-2.opus` (`11670_10604_000148`, 15.96 s), added as `a1_<tag>`, `a2_<tag>` and `a3_<tag>` and
placed end to end on `t2` (`c1_<tag>` to `c3_<tag>`). The first and the third are real takes: the
same reader reads the same stanza of Unamuno's poem twice in one recording (MLS keeps both, with
the same transcript), and the middle one is the stanza that follows the first reading.

**Brief:** in English, quoting the Spanish stanza and the other line; it names the take to keep
("its second reading"), not the clip.

**Word table** (`mls-es-two-takes-words`, recipe `utterances` with one asset per utterance):
one row per utterance with the MLS transcript's text (lower case, no punctuation, as MLS ships
it), each from 0 on its own asset. The stanza's text is in the table twice, so its checks name
`occurrence` (table order: `a1_<tag>` before `a3_<tag>`).

**Reference** (mechanical): keep `a2_<tag>` and `a3_<tag>` whole.

**Checks** (all required):
- `first-take-dropped` (`wordsDropped`, the stanza, occurrence 1).
- `second-take-kept` (`wordsKept`, the stanza, occurrence 2): dropping both takes fails.
- `other-line-kept` (`wordsKept`, the other line): removing the middle clip as well fails.

**Oracle:** `clip delete c1_<tag>`. `pnpm eval check`: passes, word keep F1 1. **Null solution**
fails `first-take-dropped`.

**Known gaps:** the order of the clips is not checked (the brief does not ask for it). The two
takes are whole clips, so the task does not test cutting inside a clip (`libri-keep-passage` does).

**Attribution:** audio and quoted text from Multilingual LibriSpeech by Pratap, Xu, Sriram,
Synnaeve and Collobert (Facebook AI), CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/;
OpenSLR SLR94, Spanish, dev split), LibriVox speaker 11670 reading a poem by Miguel de Unamuno
(public domain). Changed: the brief quotes the transcript's first words with Spanish accents
kept and adds an English instruction.
