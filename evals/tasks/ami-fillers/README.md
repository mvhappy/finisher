# ami-fillers

**Intent:** take every "um" and "uh" out of two minutes of a meeting and lose nothing else.

**Catches:** making many small cuts in a conversation without losing the words around them.

**Setup** (fixture `ami-es2002a-50-170`): 120 s of AMI meeting ES2002a's headset mix (50 s to
170 s of the pinned `ES2002a.Mix-Headset.wav`, recipe `segment`), 16 kHz mono, as `a1_<tag>`,
placed whole as `c1_<tag>` on `t2`. Four speakers, 300 words, 20 of them `um` or `uh`.

**Word table** (`ami-es2002a-50-170-words`, recipe `amiWords` over the segment): AMI's manual
words layer for the four speakers (annotations 1.6.2), shifted to the segment's start, with each
speaker's role from `corpusResources/meetings.xml` (A `ID`, B `PM`, C `UI`, D `ME`) and `um`
and `uh` marked as fillers (case aside). No word crosses the segment's edges (the recipe refuses
one that does).

**Reference** (mechanical): the segment minus the fillers' spans (overlapping spans merged):
21 ranges.

**Checks** (all required):
- `no-fillers` (`noFiller`): no filler is kept (a word is kept from half its span).
- `kept-id`, `kept-me`, `kept-pm`, `kept-ui` (`speakerKept`, others unbounded): cutting a filler
  must not take the words around it. Each speaker's `minKept` comes from their word count: they
  may lose what the reference loses (a word kept from half its span; only ME loses one, which
  overlaps a filler) plus max(1, round(3 % of their words)), and the bound is that share rounded
  down to three decimals:

  | speaker | non-filler words | reference loses | may lose | `minKept` |
  |---|---|---|---|---|
  | PM | 212 | 0 | 6 | 0.971 |
  | ID | 39 | 0 | 1 | 0.974 |
  | ME | 22 | 1 | 2 | 0.909 |
  | UI | 7 | 0 | 1 | 0.857 |

  A flat 0.9 would let the project manager lose 21 words in a row (a sentence and more, about
  23 s) while the user interface designer failed on one clipped word; with these bounds a solution
  that cuts one 13-word sentence of the project manager's fails `kept-pm`
  (`packages/eval/src/speech-tasks.test.ts`).

**Oracle:** delete `c1_<tag>` and place the 21 kept source ranges end to end on `t2`.
`pnpm eval check`: passes, word keep F1 1. **Null solution** fails `no-fillers` (20 of 20
kept).

**Known gaps:** the agent's own 8C transcript decides which fillers it sees; a filler the ASR
leaves out is still in this table and must still go. Up to about 3 % of a speaker's words (at
least one) may be lost without failing.

**Attribution:** audio and word annotations from the AMI Meeting Corpus, (c) the AMI Consortium
and the University of Edinburgh, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/;
LICENCE.txt in the annotations), meeting ES2002a. Changed: a 120 s excerpt; the word times
shifted to it.
