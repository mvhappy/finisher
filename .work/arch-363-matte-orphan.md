# arch-363-matte-orphan

Goal: #363 (rescoped): a failed copy into assets/ removes its temp file; the replay never removes a record's file. The orphan sweep stays open on #363.
Status: reviewed twice (no blockers left), full set run; landing (refs #363, the issue stays open for the sweep).
Next step: land.
Blockers/questions: none.
Last verification: 2026-11-20 full set: pnpm test 5741 pass, gates, e2e, clippy pass; cargo test only the known #348 flake; media-matte 32/32 after the test tightening.
