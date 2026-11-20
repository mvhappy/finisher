# arch-372-oracle-walk

- Goal: #372: the CLI-home property test independent of other processes' temp files.
- Status: cause found (the oracle's `visits` walked a folder beside the tree, `/dev` from a Glob like
  `/dev/fd/3/*/../..`, and `lstat` met a `/dev/shm` entry another process removed: reproduced 1/55
  under load); fix: a walk beside the tree visits nothing (home files are all in the tree, links are
  not followed), with a test (fails without the fix).
- Next step: loop under load after the fix, review, land.
- Blockers/questions: none.
- Last verification: 12/12 twice alone.
