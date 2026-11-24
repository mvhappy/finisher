# fu-661-seen-store

Goal: #661 seen-rev store judgment residuals (seen_window.rs).

Status: done, awaiting review/merge into sp4c-edit-breadth.
- SeenRead::read decodes each window record once (lineage::records_with_inverses_since).
- seenGeneration without seenRev: kept ignored and documented (server strips a kept
  principal's seenRev but keeps the payload's seenGeneration); pinned by a test.
- Store cap tested alone: store_cap_refuses_a_write_that_does_not_apply.
- Forward-built base (snapshot 200, base 201, head 206): clean CONFLICT/commit, no bug.

Next step: review, merge; db/committed.rs is also changed by fu-637-floor-wire
(non-overlapping hunks; trial merge clean).

Blockers/questions: none.

Last verification: cargo test -p fin-store --no-fail-fast (1146 pass, known
scan::non_utf8_names_are_foreign fails); clippy -D warnings clean.
