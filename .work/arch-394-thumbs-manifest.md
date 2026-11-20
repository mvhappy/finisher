# arch-394-thumbs-manifest

- Goal: #394: media-thumbs reads_proxy_when_present independent of scheduling.
- Status: cause found (`JobEngine.end` tells waiters, then deletes the job directory; the test read
  `jobs/<id>/in/manifest.json` after the request returned: reproduced 1/55 under load, and once in
  a full pnpm test); fix: the test's registry keeps a copy of each thumbnails job's manifest at the
  end of its `prepare`, and the test reads the copy.
- Next step: loop under load after the fix, review, land.
- Blockers/questions: none.
- Last verification: 10/10 alone.
