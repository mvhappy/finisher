# md1-363-matte-sweep

Goal: #363 phase 1 (Rust only): orphan matte sweep at project open. fin-store `file_refs.rs` +
`tick.rs` soleWriterEpoch, fin-node `media/matte_sweep.rs` + `Engine.sweepMattes`, the
`media-matte.{d.ts,js}` binding. Phase 2 (finisherd wiring) waits for arch-d40-schema9,
arch-309-undo-person, arch-309-rollback-person to land.

Status: design facts checked; no code yet. Blocked on fact 2 below.

Next step: owner/MD1 answer on fact 2, then tests first (fin-store file_refs, then fin-node).

Blockers/questions:
- Fact 2 partly false: a lone acquisition claims base+1, base = max(record epoch, every claim,
  highest segment epoch, our registry epoch). A leftover claim (our own retried attempt that
  landed, a back-off whose claim removal failed, a crashed foreign acquirer) makes it +2 or
  more with `wait` false, so `soleWriterEpoch` breaks for good (no re-bootstrap). Safe, but
  can disable the sweep permanently on that project.

Last verification: none yet (branch at home/sp4c-edit-breadth aeab0d0ed).
