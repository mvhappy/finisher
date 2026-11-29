// A plugin command's `data` as the caller is answered it (8J Task 3, Decision 5; spec fc §6.3 M2,
// M3), on `plugin.command.run`'s answer (`command-run.ts`) and on every view of a plugin-family
// job (`jobs/rpc.ts` `viewsFor`: `jobs.get`, `wait`, `list`, `watch`, `pause`, `resume`), so a
// job's `result` is never a way around it.
// - **Who:** an agent caller (`isAgentCaller`): an `agent` or `mcp` principal, or any principal
//   whose requests come from an agent's process (a chain `origin`, which also covers a person's
//   credential called from a session's CLI). A person gets `data` as the plugin sent it.
// - **M2, the scrub:** every string, object keys too, loses its host paths as a hook's text does
//   (`hooks/engine.ts`): a path in the project's folder becomes relative to it, the host's and
//   the project's roots (`PluginHost.rootsOf`: server data, the home, the temp folder, the open
//   projects, libraries and linked folders) go whole in their native, `\\?\`, `/`-separated and
//   `file:` URL forms, and every other absolute path is `<path>` (drive, `\\?\` and UNC forms
//   too); a project-relative path stays as it is. In a string value, every control and bidi
//   character becomes a space (keys, numbers and the JSON structure are untouched). Two keys the
//   scrub makes one are both kept (` (2)`, ` (3)` …).
// - **M3, the spill:** scrubbed `data` whose JSON is over `DATA_INLINE_MAX` (16 KiB, the built-in
//   agent's tool-result view, `agent/builtin/loop.ts`) is written to the caller's session
//   workspace (`agent/workspace/spill.ts`) and answered as `{spilled: {file, bytes}}`; a caller
//   with no session (an MCP client, a hook's or a workflow's credential, a peer process that
//   cannot be cleared) or whose workspace is full gets `{truncated: true, bytes}`. The 1 MiB
//   limit of a command's answer (the envelope line) is everyone's, unchanged.
import { actsForAgent, isAgentSession, type JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { chainOf } from "../../chain/chain.ts";
import { type Spilled, sessionWorkspace, spillPart, writeSpill } from "../../agent/workspace/spill.ts";
import { rebase, rootStripper, stripDataPaths } from "../scrub.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import { CONTROL_CHARS, hostRoots } from "./log.ts";

/** The largest scrubbed `data` (its JSON, UTF-8 bytes) an agent caller is answered inline. */
export const DATA_INLINE_MAX = 16 * 1024;

/** `data` as a caller is answered it: inline, spilled to its workspace, or only its size. */
export type Shown = { readonly data: unknown } | { readonly spilled: Spilled } | { readonly truncated: true; readonly bytes: number };

/** What the scrub and the spill read (the server's: `handlers.ts`). */
export interface CommandDataDeps {
  /** The known roots of a text about a project (`PluginHost.rootsOf`); `hostRoots()` without it. */
  readonly rootsOf?: ((projectId: string | undefined) => readonly string[]) | undefined;
  /** A project's folder while it is open here (the registry's). */
  readonly dirOf?: ((projectId: string) => string | undefined) | undefined;
  /** An agent session by id: its project (the store's); `undefined` for a credential with no session. */
  readonly sessionById?: ((id: string) => { readonly id: string; readonly projectId: string } | undefined) | undefined;
  /** The session workspace's limit (default `WORKSPACE_MAX`). */
  readonly workspaceMax?: number | undefined;
}

/** Who asks: an agent caller or not, and the agent session whose workspace a spill goes to. */
export interface DataCaller {
  readonly agent: boolean;
  readonly session?: string | undefined;
}

/** An agent caller (module docs): `viewsFor`'s test, asked once per call. */
export const isAgentCaller = (options: object): boolean => callerOf(options).agent;

/**
 * The caller of a chained call (module docs). The session is an `agent` principal's own, else the
 * session whose CLI's process the connection's peer descends from; the origin is asked only for
 * a caller that is not already an agent's.
 */
export function callerOf(options: object): DataCaller {
  const c = chainOf(options);
  if (c === undefined) return { agent: false };
  if (actsForAgent(c.principal)) return { agent: true, ...(isAgentSession(c.principal) ? { session: c.principal.id } : {}) };
  const o = c.origin?.();
  if (o === undefined) return { agent: false };
  return { agent: true, ...("session" in o ? { session: o.session } : {}) };
}

/** What `forCaller` needs, built only for an agent caller: the scrub, and where a spill goes. */
export interface DataCtx {
  readonly scrub: () => (t: string) => string;
  /** Writes the scrubbed JSON for the caller's session; `undefined`: no session. */
  readonly spill?: ((json: string) => Promise<Spilled | "full" | "refused">) | undefined;
}

/**
 * The M2 text scrub (module docs) for `roots`, with `projectDir`'s paths made relative to it:
 * the scrub of a plugin's `log` (`stripPluginPaths`) with `roots` whole, in its strictest form
 * (`stripDataPaths`: a path after any separator, one part or many, spaces and all).
 */
export function dataScrubber(roots: readonly string[], projectDir?: string): (t: string) => string {
  const strip = rootStripper(roots);
  return (t) => stripDataPaths(projectDir === undefined ? t : rebase(t, projectDir, "."), strip);
}

/** `v` with every string scrubbed (keys too) and a string value's control characters a space. */
export function scrubData(v: unknown, scrub: (t: string) => string): unknown {
  if (typeof v === "string") return scrub(v.replace(CONTROL_CHARS, " "));
  if (Array.isArray(v)) return v.map((x) => scrubData(x, scrub));
  if (v !== null && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
      const key = scrub(k);
      let name = key;
      for (let n = 2; Object.hasOwn(out, name); n++) name = `${key} (${n})`;
      out[name] = scrubData(x, scrub);
    }
    return out;
  }
  return v;
}

/**
 * The context of `caller`'s answer about `projectId`'s data: the project's roots and folder, and
 * the caller's session workspace (its own project's), the spill named `name` (a file name part).
 */
export function dataCtx(d: CommandDataDeps, caller: DataCaller, projectId: string | undefined, name: string): DataCtx {
  // An `mcp` principal has no session (`callerOf`), so an MCP client's large data is always
  // `truncated`: it has no workspace to spill to.
  const session = caller.session === undefined ? undefined : d.sessionById?.(caller.session);
  const projectDir = session === undefined ? undefined : d.dirOf?.(session.projectId);
  return {
    scrub: () => dataScrubber(d.rootsOf?.(projectId) ?? hostRoots(), projectId === undefined ? undefined : d.dirOf?.(projectId)),
    ...(session === undefined || projectDir === undefined
      ? {}
      : { spill: (json: string) => writeSpill(sessionWorkspace(projectDir, session.id), spillPart(name), json, d.workspaceMax === undefined ? {} : { workspaceMax: d.workspaceMax }) }),
  };
}

/**
 * A plugin-family job's error as an agent caller views it, as `plugin.command.run` answers it
 * (`command-run.ts` `asError`): the plugin's own fix (`details.fix`, the SDKs' wire form) dropped,
 * since an agent would follow it as the host's next action, and every other text scrubbed (M2).
 */
export function errorForAgent(e: NonNullable<JobView["error"]>, scrub: (t: string) => string): NonNullable<JobView["error"]> {
  const { fix: _plugins, ...details } = e.details as Record<string, unknown>;
  const text = (t: string) => scrub(t.replace(CONTROL_CHARS, " "));
  return { ...e, message: text(e.message), details: scrubData(details, scrub) as Record<string, unknown>, ...(e.fix === undefined ? {} : { fix: text(e.fix) }) };
}

/** `data` as the caller is answered it (module docs); a person's as it is. */
export function forCaller(agentCaller: boolean, data: unknown, ctx: DataCtx): Effect.Effect<Shown> {
  if (!agentCaller) return Effect.succeed({ data });
  return Effect.promise(async (): Promise<Shown> => {
    const scrubbed = scrubData(data, ctx.scrub());
    const json = JSON.stringify(scrubbed) ?? "null";
    const bytes = Buffer.byteLength(json);
    if (bytes <= DATA_INLINE_MAX) return { data: scrubbed };
    const spilled = ctx.spill === undefined ? undefined : await ctx.spill(json);
    return spilled !== undefined && typeof spilled === "object" ? { spilled } : { truncated: true, bytes };
  });
}

/** The server's `CommandDataDeps` (8J Task 3): the plugin host's roots, the registry's folders, the agent store's sessions. */
export const commandDataOf = (ctx: HandlerCtx): CommandDataDeps => ({
  ...(ctx.pluginCommands === undefined ? {} : { rootsOf: (p: string | undefined) => ctx.pluginCommands!.host.rootsOf(p) }),
  dirOf: (p) => ctx.registry.dirOf(p),
  sessionById: (id) => ctx.agents.store.get(id),
});
