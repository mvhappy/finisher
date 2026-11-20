# arch-379-paths-teardown

- Goal: #379 (secondary failure only): paths.test's teardown when its setup failed.
- Status: the teardown read `c.close` of a client the failed `beforeEach` never made (and would have
  stopped the previous test's server); now each test's own temp dir, server and client, unset until made (review: the dir too).
  The primary failure (a server not ready within 60 s) was not reproduced in 97 runs under load up
  to 33 and stays open on #379.
- Next step: run the file, review, land.
- Blockers/questions: none.
- Last verification: none yet.
