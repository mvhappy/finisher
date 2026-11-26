# fu-567-effect-range-edges

Goal: #567: a range keeps the whole evaluation's effect-number pieces (as #227 did for gain
and pan), so keyframed effect numbers at fractional range edges mix bit for bit.
Status: built; eval corpus re-blessed (3 rows of 21-audio-effects), digests re-pinned, A0
12-pre-roll plan regenerated, no A0 output moved (no AUDIO_VERSION bump); spec 6 §8.2.
Next step: review and merge; then close #567 citing the merge commit.
Blockers/questions: none.
Last verification: cargo test -p fin-core -p fin-audio -p fin-eval (1918 pass); pnpm gates (57 passed).
