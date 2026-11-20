# arch-363-matte-orphan

Goal: #363 (rescoped): a failed copy into assets/ removes its temp file; the replay never removes a record's file. The orphan sweep stays open on #363.
Status: narrowed after review (hook cleanup dropped); tests pass, the temp test fails on the old source; re-review next.
Next step: Codex review, full set, land.
Blockers/questions: none.
Last verification: 2026-11-20 media-matte + idem-scope 38/38; typecheck clean.
