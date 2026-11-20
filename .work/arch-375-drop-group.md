# arch-375-drop-group
Goal: #375 a review rejection over 4,096 origins is one store transaction (fin-store drop_many group).
Status: plan decided (design review 2026-11-20); implementation next.
Next step: fin-store tests first (drop_many.rs), fin-node dropMany, HistoryOp, writeDrops one path, remove #355 partial bookkeeping.
Blockers/questions: none.
Last verification: none yet.
