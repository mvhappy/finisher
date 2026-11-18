# sp8c-t13-fix

## Goal
Fix the fresh review of 8C Task 13 (model manager) on top of `sp8c-t13-v2`, merged with `sp8c-v2`.

## Status
- Merged `sp8c-v2` (conflicts: fin-node lib.rs, names_rpc.rs, regenerated core-types).
- Fixed: scopes.ts split (scope-checks.ts); re-verifies registered in fin-node (joined, MODEL_IN_USE
  {reason: verifying}, `need` waits); late `failed`/`ready` with no row ignored; only digest
  failures delete; start-up checks on first `register` after `start`; Location scheme check;
  MODEL_UNKNOWN doc; explicit manifest sources; proxy-free fix text; generated ModelPath reused.

## Next step
Run the full verification list; open the deferred Gitea issues; push.

## Blockers/questions
None.

## Last verification
In progress.
