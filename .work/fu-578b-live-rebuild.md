# fu-578b-live-rebuild (#578, part b; stacked on fu-578a-catching-up)

Goal: a server that keeps the project open rebuilds a database whose seed differs
without reopening it (spec 4 §3.8 "As built (#578, fin-store::rebuild::live)").

Status: built, plus the review fixes of 2026-11-25: cancel reaches the scans and the
import pass and precedes verify; the swap check counts committed row changes (hooks);
status SEED_DIFFERS shows rebuild "waiting" and discarded; unbounded deferral recorded
as a residual; an unreported build is discarded; in-session builds salvage no other build.

Next step: coordinator review; land fu-578a first (or both).

Blockers/questions: none.

Last verification: see the latest commit message.
