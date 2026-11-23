# plug-510-cache-metadata

- Goal: #510: an analysis-cache file whose metadata cannot be read is CACHE_IO, its row kept (plan Task 19).
- Status: implemented; Fable review blocker (ENOTDIR) and should-fixes 3-4 fixed, item 2 filed as #538; re-review running.
- Next step: review (Codex at its usage limit until 19:34 its clock; Fable fresh-context reviewer instead); land.
- Blockers/questions: none.
- Last verification: cargo test -p fin-node ok (analysis_cache 33, analysis_cache_io 2), clippy -p fin-node --all-targets -D warnings ok.
