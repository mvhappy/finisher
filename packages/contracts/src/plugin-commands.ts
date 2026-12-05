// Plugin commands over RPC (sub-project 8B Task 9; spec §3.8). The shapes are fin-plugin-api's
// generated types (`PluginCommandList`, `PluginCommandRunRequest`, `PluginCommandRunResult`);
// the request schema below decodes the wire and is pinned to the generated type, so the two
// cannot drift (`_RequestMatches`).
import type { PluginCommandList, PluginCommandRunRequest, PluginCommandRunResult } from "@finisher/core-types";
import { Schema } from "effect";
import { ClientContext } from "./client-context.ts";
import { GenerationSchema } from "./rpc/project.schemas.ts";
import { strictStruct } from "./strict.ts";

export type { CommandOutcome, PluginCommandInfo, PluginCommandList, PluginCommandRunRequest, PluginCommandRunResult } from "@finisher/core-types";

/** `plugin:<@publisher/name>/<command>`: the registry name 7B's command rules match. */
export const PLUGIN_COMMAND_NAME = /^plugin:@[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}$/;

/**
 * `plugin.commands` (`project.read`): the commands the caller can run and their digest. With
 * `projectId` (8I Task 11a), only the commands of plugins offered in that project (fc §4.6), and
 * the digest of that list.
 */
export const PluginCommandsPayload = Schema.Struct({ projectId: Schema.optionalKey(Schema.String) });
export { PluginCommandsSuccess } from "./rpc-results.ts";
export type PluginCommandsResult = PluginCommandList;

/**
 * `plugin.command.run` (`project.read`; `project.write` when the command writes): runs the
 * command on `projectId`'s `branch` (`main` when absent) with `args`; `dryRun` validates the
 * returned transaction against the snapshot the plugin saw and commits nothing. `seenRev` (arch D41):
 * the rev a person's `fin` last read on the branch; an `agent` or `mcp` invoker's is the cursor
 * the server keeps, read when the command is invoked, and a value it sends is ignored.
 * `seenGeneration` (#690): the generation that `seenRev` was read at, judged as a `tx.commit`'s
 * (`TxCommitPayload.seenGeneration`); without one, the pinned snapshot's. Ignored with the
 * `seenRev` of an `agent` or `mcp` invoker. Announced as [`PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY`].
 * `clientContext` (arch D50, 8K Task 10): what the caller's editor shows, handed to the plugin.
 * Strict (`strictStruct`): it never carries an `actionRef`, `inputs` or a confirmation `token`,
 * which are a surface write's (`plugin.ui.act`); any key it does not name is a schema error.
 */
export const PluginCommandRunPayload = strictStruct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  name: Schema.String,
  args: Schema.optional(Schema.Unknown),
  dryRun: Schema.optional(Schema.Boolean),
  seenRev: Schema.optional(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER))),
  seenGeneration: Schema.optional(GenerationSchema),
  clientContext: Schema.optional(ClientContext),
});

/**
 * The `server.hello` capability of a server whose `plugin.command.run` takes `seenGeneration`
 * (#690). Without it a person's `fin` sends its cursor only when it was read at the branch's
 * generation now, else the head it sees, and no generation.
 */
export const PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY = "plugin.command.seenGeneration" as const;
// The answer (`PluginCommandRunResult`, 8J Task 3, spec fc §6.3 M2, M3): a person's `data` as the
// plugin returned it; an agent caller's (`agent`, `mcp`, or any caller from an agent's process)
// path-scrubbed, and over 16 KiB of scrubbed JSON `{spilled: {file, bytes}}` (a file in its
// session's workspace) or `{truncated: true, bytes}` in place of `data`. At most 1 MiB for all.
export { PluginCommandRunSuccess } from "./rpc-results.ts";
export type PluginCommandRunReply = PluginCommandRunResult;

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
type Wire = { -readonly [K in keyof typeof PluginCommandRunPayload.Type]: (typeof PluginCommandRunPayload.Type)[K] };
type Generated = { [K in keyof PluginCommandRunRequest]-?: Exclude<PluginCommandRunRequest[K], null> };
type WireAll = { [K in keyof Wire]-?: Exclude<Wire[K], undefined> };
/** Compile-time: the wire schema has the generated request's fields and types. */
export const _RequestMatches: Same<keyof WireAll, keyof Generated> = true;
