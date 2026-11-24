# d51-t3-typed-errors (errors plan Task 3, #323)

## Goal
Typed `FinError` details by code, writers checked in tests (`finish()`, server strict mode), the ratchet.

## Status
- Built: contracts `detailsOf`/`checkDetails`/`DetailsArgs`, generated `ERROR_DETAILS_SCHEMA`; typed `finError` + `finErrorRaw`; strict check at `protocol.ts` `client.write`; `finish()` check, `catalogue_details.rs`; `FIN_STRICT_ERRORS=1` in vitest, e2e, fin's test server.
- Uncatalogued codes settled (coordinator 2026-11-24): SANDBOX_ENV, FONT_MISSING typed rows (internal); IO_ERROR, PROTOCOL_MISMATCH, JOB_INPUT_INVALID, FONT_UNPINNED Open rows admitted by the ledger gate's new `uncatalogued` break kind; LEASE_HELD, STORE_BUSY test sites use finErrorRaw. finisherd, contracts, preview tsc clean.

## Next step
- 3.3: finisherd suite under strict mode, one file at a time with a 300 s cap (a batch of 87 files hung 2 h: first quarter, agent-*); grep logs for `FIN_STRICT_ERRORS:`; declare rows only for refusals. Then fin suite (FIN_REQUIRE_SERVER=1). Export CARGO_TARGET_DIR first: fresh-bins otherwise builds into the checkout's target/.
- 3.4 spec done for arch §19, §4 rule 5, control-plane §4.13; still: the plan's Task 3 "As built" note (step 3.1's encode point: protocol.ts strictFrame), tick steps.
- 3.5 clippy, gates, typechecks.

## Blockers/questions
- Stopped 2026-11-24 at 24 GB free (rule: stop under 25 GB).
- First quarter's partial run: no strict refusals logged; failures seen are not strict-mode (agent-console budget-card tests: card undefined) — check against the base.
- HTTP front error bodies (`http/front.ts` send) are not strict-checked; only the RPC protocol.

## Last verification
- cargo test -p fin-errors: ok. node --test scripts/check-error-ledger.test.mjs: 14 passed. check-error-ledger.mjs: ok.
