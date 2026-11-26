# l4-flake-364

Goal: #364, pipeline_memory_bounded flaky in loaded workspace runs (process-wide RSS).
Status: done; the test measures its peak RSS in a child process where it runs alone. Ready for review and merge into sp4c-edit-breadth.
Next step: review, merge, close #364 citing the merge commit.
Blockers/questions: none.
Last verification: full fin-workers unit binary 11/11 under load (growth 18-20 MB), the test alone 20/20; media_look the_family_starts_no_process passes; clippy -D warnings on fin-workers --all-targets.
