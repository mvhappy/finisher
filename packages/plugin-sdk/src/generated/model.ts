/* eslint-disable */
/**
 * Generated from schema/fin-core.schema.json by scripts/generate.mjs.
 * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/core-types generate`.
 */

/** The fin-core model schema this SDK's ops and types are written in (core-types' `SCHEMA_VERSION`). */
export const MODEL_SCHEMA = 11;

/**
 * The oldest model schema that reads ops of `MODEL_SCHEMA` (fin-core's `floor_for`, #720), stamped as
 * `minSchemaVersion` beside it; `undefined` when it is `MODEL_SCHEMA` itself (after a breaking step).
 */
export const MODEL_FLOOR: number | undefined = undefined;
