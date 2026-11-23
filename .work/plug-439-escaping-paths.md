# plug-439-escaping-paths

- Goal: #439 follow-up (owner 2026-11-23): a relative path whose `..` escapes the project is redacted and refused like an absolute one (plan Task 21).
- Status: implemented (fin-core `outside_project`, one name rule), specs and changelog updated.
- Next step: review; land; close #439.
- Blockers/questions: none.
- Last verification: cargo test -p fin-core --test plugin_paths 10/10, clippy -p fin-core -D warnings ok, cargo test -p fin-plugin-test ok.
