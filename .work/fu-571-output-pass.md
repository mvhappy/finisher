# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Review blockers B1–B3 fixed; the combined check has no findings; allow-list empty.
- Inputs take the answers' forms (library kinds ["*"], tagged poll, fullScan; export store
  "journal"); old forms stay accepted.
- Docs: arch D39 note and agent spec §11.2 state the scope, renames and the check's boundary.
- Not merged into sp4c-edit-breadth (coordinator merges).

## Next step
- Disk fell to 22 GB free (stopped by rule): free space, then finish verification:
  fin-core/fin-jobs/fin-journal tests (without the fin-store feature), clippy, finisherd and
  preview vitest (jobs-rpc: the worker warning's spawner moved to details.sandbox),
  check-registry.mjs, pnpm regen no-diff, gates. Then review; merge; close #571.

## Blockers/questions
- Base failures to confirm on sp4c-edit-breadth and file/cite: agent-console "--kind raises
  another kind" (2 tests, #560); library/stages pumping ASSET_UNREADABLE (5 tests, #644).

## Last verification
- node --test output-conventions/check-registry: pass; tsc contracts, finisherd, preview: clean.
- combined check (rpc/stream/fin outputs): no findings; contracts vitest 175/175.
- cargo test -p fin, every test binary and --bin fin (FIN_REQUIRE_SERVER=1): pass.
- fin-store: scan non_utf8_names_are_foreign fails on /dev/shm (environment, as before).
