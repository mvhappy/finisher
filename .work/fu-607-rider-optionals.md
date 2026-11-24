# fu-607-rider-optionals

Goal: issue #607, the five optional findings of the generator and transition rider reviews.

Status:
- Items 1-4 done (tests, lock before kind_gate in param.set/keyframe.set/keyframe.remove,
  reserved enabled before notYet in effect.add, range.rs doc wrap).
- Item 5: fin-workers tests at integration, running.

Next step: fin-workers tests, clippy, gates; report.

Blockers/questions: none.

Last verification: cargo test -p fin-core passes.
