# fu-726a-since-changes (#726 part 1)

Goal: a seen-rev refusal names what met it: the transitions at a changed item's cuts, and
what met every position that differs (not the first one's track only).

Status: judge change and tests committed (cases_726.rs, the cases_723 contrast label).

Next step: review, then merge into sp4c-edit-breadth; part 2 is fu-726b-ripple-exact.

Blockers/questions: none.

Last verification: cargo test -p fin-core; cargo test -p fin-store --test seen_rev; clippy
-D warnings (fin-core, fin-store, test-hooks); fin cli_seen_live needs a finisherd build here.
