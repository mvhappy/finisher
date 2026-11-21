# arch-410-path-rules-timing

- Goal: #410: agent-path-rules "500 path rules" independent of machine load.
- Status: cause: an unconditional wall-clock median bound (20 ms; about 2 ms idle) beside the test's
  real claim, the realpath call count (asserted, unchanged); fix: the time bound only with
  FIN_STRICT_TIMING=1, as the repository's other timing tests do.
- Next step: run the file, review, land.
- Blockers/questions: none.
- Last verification: seen failing once in a full pnpm test (23.3 ms); 30/30 alone.
