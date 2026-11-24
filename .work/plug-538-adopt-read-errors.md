# plug-538-adopt-read-errors

- Goal: #538 analysis cache adoption deletes a row-less pair only when it is gone or fails its content check; a read error (EACCES, EMFILE, EIO, busy) warns and leaves the files; a kind directory that is a link reads as gone, not CACHE_IO.
- Status: started; implementation delegated.
- Next step: tests, implement in crates/fin-node/src/analysis/{adopt.rs,store.rs}, review, land.
- Blockers/questions: none.
- Last verification: none yet.
