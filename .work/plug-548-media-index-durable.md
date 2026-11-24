# plug-548-media-index-durable

- Goal: #548 check whether a lost gc delete in the media cache index (WAL, synchronous=NORMAL) can stand over a recommit's files after a power loss; apply #509's fix (index synced before files are placed) if so.
- Status: hazard confirmed and fixed (subagent, checked): Index::sync before the rename into place; review and gates next.
- Next step: review, gates, land.
- Blockers/questions: none.
- Last verification: media_cache 29, _pcm 1, _proxies 7 ok; clippy, fmt ok; gates 54/54 (integration up to date).
