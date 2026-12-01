# ami-one-speaker

**Intent:** keep only what one person in a meeting says.

**Catches:** selecting by who is speaking, across a conversation of several voices.

**Setup** (fixture `ami-es2002a-180-352`): 172 s of AMI meeting ES2002a's headset mix (180 s to
352 s, recipe `segment`; 352 s is the nearest point after 3 minutes that no word crosses), as
`a1_<tag>`, placed whole as `c1_<tag>` on `t2`. 290 words: the project manager (B, `PM`) 82,
the industrial designer (A, `ID`) 72, the marketing expert (D, `ME`) 96, the user interface
designer (C, `UI`) 29.

**Word table** (`ami-es2002a-180-352-words`, recipe `amiWords`): as in `ami-fillers`, over this
segment.

**Reference** (mechanical): the project manager's turns, their words merged across pauses of at
most 1 s: 9 ranges. With them, every other speaker keeps at most 6.9 % of their words (ID),
because some talk over the project manager.

**Needs:** `8C` and `speakerLabels` (owner decision, 2026-11-28). `speakerLabels` is a need the
harness knows (`KNOWN_NEEDS` in `packages/eval/src/check.ts`) but does not meet (`MET_NEEDS` in
`drive.ts`), so in a run, and in `pnpm eval check`, the task is `skipped: needs speakerLabels`
until fin's transcripts say who spoke. Its oracle and null solution are still proven, with the
need taken as met, by `packages/eval/src/speech-tasks.test.ts`.

**Checks** (required): `project-manager-only` (`speakerKept PM`, at least 0.9 of their words kept
and at most 0.1 of each other speaker's).

**Oracle:** delete `c1_<tag>` and place the 9 turns end to end on `t2`: passes, word keep F1 1
(`speech-tasks.test.ts`). **Null solution** fails (every speaker 100 % kept).

**Known gaps:** 8C's transcripts carry no speaker (diarization was cut from 8C v1: the
transcript's `speaker` is reserved and always absent), so an agent has only the words and their
times to tell the project manager from the others, which is why the task needs
`speakerLabels` and is skipped until diarization exists. The 0.1 bound on others allows short overlaps.

**Attribution:** audio and word annotations from the AMI Meeting Corpus, (c) the AMI Consortium
and the University of Edinburgh, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/;
LICENCE.txt in the annotations), meeting ES2002a; roles from `corpusResources/meetings.xml`.
Changed: a 172 s excerpt; the word times shifted to it.
