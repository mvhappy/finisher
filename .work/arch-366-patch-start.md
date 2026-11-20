# arch-366-patch-start

- Goal: #366, `patches_page_at` starts a page from the previous page's end state (plan Task 7).
- Status: 7.1-7.3 done (store field `patch_ends`, tests, spec); review and full set next.
- Next step: Codex review, full set, land.
- Blockers/questions: none.
- Last verification: `cargo test -p fin-store --test patches_at` and lib tests pass; clippy clean.
