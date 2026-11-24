# plug-538-adopt-read-errors

- Goal: #538 analysis cache adoption deletes a row-less pair only when it is gone or fails its content check; a read error (EACCES, EMFILE, EIO, busy) warns and leaves the files; a kind directory that is a link reads as gone, not CACHE_IO.
- Status: implemented; review (claude-m Fable, Codex at its limit): no code blockers; spec corrected, `changed` kept, dead `truncated` dropped.
- Next step: gates, re-merge, land.
- Blockers/questions: none.
- Last verification: after re-merge: fin-node analysis_cache 33, _io 6, _durability 2 ok; clippy ok; gates 54/54.
