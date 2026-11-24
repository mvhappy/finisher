# plug-548-media-index-durable

- Goal: #548 check whether a lost gc delete in the media cache index (WAL, synchronous=NORMAL) can stand over a recommit's files after a power loss; apply #509's fix (index synced before files are placed) if so.
- Status: started; implementation delegated.
- Next step: confirm the hazard, test (power-loss simulation as analysis_cache_durability.rs), fix in crates/fin-node/src/media/cache/{index.rs,commit.rs}, review, land.
- Blockers/questions: none.
- Last verification: none yet.
