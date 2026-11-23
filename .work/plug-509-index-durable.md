# plug-509-index-durable

- Goal: #509: after a power loss an index row cannot stand over a later commit's files (plan Task 20).
- Status: implemented (Index::sync before placing files), spec §8.1 note; review next.
- Next step: review; land.
- Blockers/questions: none. Follow-up #548 (media cache index).
- Last verification: cargo test -p fin-node ok (analysis_cache_durability 1, analysis_cache 33, analysis_cache_io 3), clippy -p fin-node --all-targets -D warnings ok.
