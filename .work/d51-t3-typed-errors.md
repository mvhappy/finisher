# d51-t3-typed-errors (errors plan Task 3, #323)

## Goal
Typed `FinError` details by code, writers checked in tests (`finish()`, server strict mode), the ratchet.

## Status
- Built: contracts `detailsOf`/`checkDetails`/`DetailsArgs`, generated `ERROR_DETAILS_SCHEMA`; typed `finError` + `finErrorRaw`; strict check at `protocol.ts` `client.write`; `finish()` check, `catalogue_details.rs`; `FIN_STRICT_ERRORS=1` in vitest, e2e, fin's test server.
- Uncatalogued codes settled (coordinator 2026-11-24): SANDBOX_ENV, FONT_MISSING typed rows (internal); IO_ERROR, PROTOCOL_MISMATCH, JOB_INPUT_INVALID, FONT_UNPINNED Open rows admitted by the ledger gate's new `uncatalogued` break kind; LEASE_HELD, STORE_BUSY test sites use finErrorRaw. finisherd, contracts, preview tsc clean.

## Next step
- 3.3: server + fin suites under strict mode in batches; declare rows the runs show.
- 3.4 spec (arch §19 incl. the `uncatalogued` break kind, §4, control-plane §4.13); plan "As built" note.
- 3.5 clippy, gates, typechecks.

## Blockers/questions
- HTTP front error bodies (`http/front.ts` send) are not strict-checked; only the RPC protocol.

## Last verification
- cargo test -p fin-errors: ok. node --test scripts/check-error-ledger.test.mjs: 14 passed. check-error-ledger.mjs: ok.
