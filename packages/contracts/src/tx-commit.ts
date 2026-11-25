// `tx.commit {dryRun: true}` (spec 4 §4.9.7 question 10, owner decision 2026-11-21): the
// server's plan of a commit, answering the `CommittedTx` the commit would make with nothing
// kept or published, for a principal holding only `project.read`. Every layer that tells a
// dry run from a real commit (scopes, the handler, the agent stages) reads `isDryRunCommit`.
import { PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY } from "./plugin-commands.ts";

/** The `server.hello` capability of a server that plans `tx.commit {dryRun: true}`. */
export const TX_COMMIT_DRY_RUN_CAPABILITY = "tx.commit.dryRun" as const;

/**
 * The `server.hello` capability of a server whose plan answers `deduped: true` when the txId is
 * already committed (the answer is that commit, not a plan; #617). Without it a client cannot tell
 * the two apart and looks the key up again.
 */
export const TX_COMMIT_DEDUPED_CAPABILITY = "tx.commit.dryRun.deduped" as const;

/**
 * The `server.hello` capability of a server whose store judges `tx.seenRev`, stamped on its
 * `agent` and `mcp` writes from the read cursors it keeps (`branch.seen`, arch D41, #303; on
 * since #634, with schema 9 and the store's judgment). Without it a `fin` knows nothing is
 * judged against what it read, and sends no `seenRev`.
 */
export const TX_SEEN_REV_CAPABILITY = "tx.seenRev" as const;

/** The features `server.hello` announces beside the RPC tags (arch D39: additive, no version bump). */
export const SERVER_FEATURES: ReadonlyArray<string> = [TX_COMMIT_DRY_RUN_CAPABILITY, TX_COMMIT_DEDUPED_CAPABILITY, TX_SEEN_REV_CAPABILITY, PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY];

/** Whether a `tx.commit` payload asks for the dry run (`dryRun: true`; anything else commits). */
export function isDryRunCommit(payload: unknown): boolean {
  return payload !== null && typeof payload === "object" && (payload as { readonly dryRun?: unknown }).dryRun === true;
}
