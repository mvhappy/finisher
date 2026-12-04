// File commands over RPC (8L Task 7; plan Decisions 1 and 4; fc §3.11): `plugin.file.list` lists
// the file commands a caller can run, `plugin.file.run` runs one by its registry name
// (`plugin:<id>/<command>`, the namespace of the plugin's `commands`). The shapes are
// fin-plugin-api's generated types (`PluginFileList`, `PluginFileRunResult`); the request schema
// below decodes the wire and is pinned to the generated type, so the two cannot drift.
import type { PluginFileRunRequest } from "@finisher/core-types";
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import * as G from "../generated/schemas.ts";
import { kept } from "../kept.ts";
import type { RulesFor } from "./rule.ts";

export type { PluginFileInfo, PluginFileList, PluginFileRunRequest, PluginFileRunResult } from "@finisher/core-types";

/** `plugin.file.list`: the caller's file commands and their digest. */
export const PluginFileListPayload = Schema.Struct({});
export const PluginFileListSuccess = kept(G.PluginFileListSchema);

/**
 * `plugin.file.run` (`project.read` and `jobs.submit`; `project.write` too for an import): runs
 * the file command on `projectId`'s `branch` (`main` when absent) with `args`. An import names the
 * file it reads in `from` (a location on the server: as `asset.probe` resolves a path for a
 * person; an agent's only under its workspace) and may `dryRun`; an export may name a folder for
 * its files in `out` (a person's; an agent's go to the shared exports folder). Naming an `out`
 * takes `project.write` besides, as `media.render`'s and `media.look`'s `out` do; an export
 * without one needs `project.read` only (amended 2026-12-02, #940 review).
 */
export const PluginFileRunPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.optional(Schema.String),
  name: Schema.String,
  args: Schema.optional(Schema.Unknown),
  from: Schema.optional(Schema.String),
  out: Schema.optional(Schema.String),
  dryRun: Schema.optional(Schema.Boolean),
});
export const PluginFileRunSuccess = kept(G.PluginFileRunResultSchema);

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
/** A request's members as present values: `?`, `null` and `undefined` dropped, `args` (any JSON; unknown on the wire) left out. */
type Shape<T> = { [K in keyof T as K extends "args" ? never : K]-?: Exclude<T[K], null | undefined> };
/** Compile-time: the wire schema has the generated request's fields (`args` apart) with the same types. */
export const _RequestMatches: Same<Shape<typeof PluginFileRunPayload.Type>, Shape<PluginFileRunRequest>> = true;
export const _RequestHasArgs: Same<keyof typeof PluginFileRunPayload.Type & "args", keyof PluginFileRunRequest & "args"> = true;

export const RPCS = [
  Rpc.make("plugin.file.list", { payload: PluginFileListPayload, success: PluginFileListSuccess, error: FinError }),
  Rpc.make("plugin.file.run", { payload: PluginFileRunPayload, success: PluginFileRunSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  // Listing is what the caller can run, filtered to it, so it needs what a run needs to read
  // (as `plugin.commands`: agent sessions hold no `plugin.read`).
  "plugin.file.list": { scopes: ["project.read"] },
  // A run reads the project and submits a job (Decision 3: a `plugin.file` job, in process); an
  // import commits through `tx.commit` as the live invoker, so it needs `project.write` too. The
  // direction is the file command's, resolved from its name (`commandWrites`, as a command's).
  // An export's `out` is checked as `media.render`'s is (`outFile`: a paired device only inside its
  // allowed roots, an agent inside its project), and naming one takes `project.write`, as
  // `media.look`'s `out` does: it writes files where the caller chooses.
  "plugin.file.run": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: ["project", "branch", "pluginCommand", "outFile"], escalate: (p, facts) => (facts.commandWrites === true || p.out !== undefined ? ["project.write"] : []) },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
