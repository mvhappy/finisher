# plug-510-cache-metadata

- Goal: #510: an analysis-cache file whose metadata cannot be read is CACHE_IO, its row kept (plan Task 19).
- Status: implemented and tested; review next.
- Next step: Codex review; land.
- Blockers/questions: none.
- Last verification: cargo test -p fin-node (17 suites ok, analysis_cache 34/34), clippy -p fin-node --all-targets -D warnings ok.
