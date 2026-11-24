# d51-t3-typed-errors (errors plan Task 3, #323)

## Goal
Typed `FinError` details by code, writers checked in tests (`finish()`, server strict mode), the ratchet.

## Status
- Built: contracts `detailsOf`/`checkDetails`/`DetailsArgs`, generated `ERROR_DETAILS_SCHEMA`; typed `finError` + `finErrorRaw`; strict check at `protocol.ts` `client.write` (`strictFrame`, `strict-errors.ts`); `finish()` check, `catalogue_details.rs`; `FIN_STRICT_ERRORS=1` in vitest, e2e, fin's test server; DETAIL_KEYS += limit, what, root, command, use.
- finisherd tsc: 27 errors left, all eight codes raised but in no catalogue row (IO_ERROR, PROTOCOL_MISMATCH, JOB_INPUT_INVALID, FONT_UNPINNED, FONT_MISSING, SANDBOX_ENV; tests: LEASE_HELD, STORE_BUSY).

## Next step
- Owner/coordinator decision on uncatalogued codes: (a) rows, class internal, typed details (recommended); (b) finErrorRaw; (c) finError takes any literal.
- Then 3.3: server + fin suites under strict mode in batches; declare rows the runs show.
- 3.4 spec (arch §19, §4, control-plane §4.13); 3.5 clippy, gates, typechecks.

## Blockers/questions
- Uncatalogued codes (above).
- HTTP front error bodies (`http/front.ts` send) are not strict-checked; only the RPC protocol.

## Last verification
- cargo test -p fin --test catalogue_details: 5 passed. fin-core events name_tables: ok.
- vitest strict-errors, contracts index + error-catalogue: 29 passed. contracts tsc: clean.
