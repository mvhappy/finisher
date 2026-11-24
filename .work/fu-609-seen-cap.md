# fu-609-seen-cap (#609)

Goal: cap the seen-rev window at SEEN_WINDOW_MAX = 1024 (SEEN_TOO_OLD past it) and make
`rebase::rewind` copy no whole Project per record, before seen-rev Task 3 wires the judge.

Status: implemented and verified; stacked on fu-608-seen-oracle (under review). Not merged.

Next step: review; merge after fu-608-seen-oracle lands, then close #609 with the merge commit.

Blockers/questions: none.

Last verification (2026-11-24, on fu-608-seen-oracle f3299d7fc): cargo test -p fin-core ok
(review follow-up: seen_rev 34 ok, clippy ok);
clippy -D warnings ok; seen_rev_props release PROPTEST_CASES=4096 x4 ok, debug 30000 x3 ok;
gates ok. Bench (release): rewind 4096 records 1.85 s -> 31-55 ms, 1024: 0.45 s -> 8-11 ms.
