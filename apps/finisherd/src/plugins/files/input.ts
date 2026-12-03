// A file command's input (8L Task 4, Decision 4; owner answer 1): a server-side location,
// resolved where the server reads it, measured at submit and copied into the job's `in/<name>`
// by the host before the plugin's process starts, so the plugin never sees a source path.
// - A person's or a device's source is what `asset.probe` reads for that principal: a path
//   relative to the project folder or an absolute one, its folders' links resolved (the host's
//   own spelling of them), routed by `probe.ts`' `routeOf`: a catalogued library file the
//   principal reaches (`library.read`) is opened beneath its library's root, an offline library
//   or a placeholder with no hydration refused as the probe refuses it (`LIBRARY_OFFLINE`,
//   `FILE_CLOUD_ONLY`); else whether it is restricted is `rootsOf`'s answer: an unrestricted
//   principal (the local person: `projects: "*"`, no roots) reads anywhere, opened beneath the
//   file's folder; any other (a paired device: the server's `allowedRoots`) only inside one of
//   its roots, opened beneath the innermost one that holds it (`PATH_NOT_ALLOWED {reason:
//   outsideRoots}` otherwise). Either way the file itself, and
//   anything below the root it is opened beneath, is never followed (fin-node `pluginFileMeasure`).
// - An agent's (`agent`, `mcp`) is only a file under its workspace: `workspace/<its session>/…`
//   or `workspace/shared/…` (agent §5.6), opened confined beneath that one folder (canonical, not
//   a link itself), not the whole `workspace/`, so no link or Windows junction on the way can
//   reach another session's folder; anything else is `PATH_NOT_ALLOWED`.
// The source then needs an extension of one of the command's `accepts` (`FILE_TYPE_REFUSED
// {accepts}`) and at most 2 GiB (`FILE_INPUT_TOO_LARGE {max}`); measured, it is the run's
// `FileInput` (`name`, `mediaType`, `bytes`, `blake3`). The kind's `prepare` stages it
// (`stageFileInput`), refusing a source that is no longer those bytes. The location is the
// host's own: it travels in the job's `host` state, never in its params.
import { lstat, realpath } from "node:fs/promises";
import { basename, dirname, join, resolve, sep } from "node:path";
import { actsForAgent, type FinError, isAgentSession, type Principal } from "@finisher/contracts";
import type { FileInput } from "@finisher/core-types";
import { pluginFileMeasure, pluginFileStage } from "@finisher/fin-node";
import { Effect } from "effect";
import { attempt, finError } from "../../errors.ts";
import { workspaceTarget } from "../../agent/workspace/place.ts";
import { type ChainProjects } from "../../chain/resolve.ts";
import { routeOf } from "../../probe.ts";

/** Where an input's file lies: the canonical folder it is opened beneath, and the file below it. */
export interface FileSource {
  readonly root: string;
  readonly path: string;
  /**
   * What the catalogue recorded of a catalogued library file (its row's `expect`): the import is
   * held to it as the probe's opener holds a probe (`FILE_CHANGED`): its size and mtime are
   * compared before the file is opened (`resolveFileSource`), its measured bytes after
   * (`measureFileInput`). Only the size travels on: the host state keeps `root` and `path`.
   */
  readonly expect?: { readonly size: number };
}

export interface SourceRequest {
  /** Who names the file: an agent's (or MCP client's) is confined to its workspace, a device's to its roots. */
  readonly principal: Principal;
  /** What `rootsOf` reads (the chain's projects, the server's `allowedRoots`). */
  readonly projects: ChainProjects;
  readonly projectId: string;
  /** The project's folder as the registry opened it. */
  readonly projectDir: string;
  /** Absolute, or relative to the project folder. */
  readonly path: string;
}

const notAllowed = (path: string, reason: string): FinError =>
  finError("PATH_NOT_ALLOWED", `${path} is not a file this caller may import from`, { path, reason }, "name a file this caller may read (an agent: under workspace/<session>/… or workspace/shared/…)");

/** The session an agent principal's workspace folder is (an MCP client has none). */
export const ownSession = (p: Principal): string | undefined => (isAgentSession(p) ? p.id : undefined);

/**
 * Where `path` (absolute, or relative to `projectDir`) lies for an agent (`agent`, `mcp`) whose
 * own session is `own` (`ownSession`): beneath its session's folder or `workspace/shared/` (`root`,
 * canonical, not a link itself), or why not (`outsideWorkspace`, `otherSession`, `linkedFolder`).
 * `folder` (an export's destination, 8L Task 6) also admits that folder itself, and one not made
 * yet.
 */
export async function agentWorkspaceOf(own: string | undefined, projectDir: string, path: string, o: { readonly folder?: boolean } = {}): Promise<FileSource | { readonly reason: string }> {
  const t = await workspaceTarget(projectDir, path);
  if (t === undefined) return { reason: "outsideWorkspace" };
  // `workspace/<session>/…` is that session's alone: an agent's own, never an MCP client's.
  if (t.sessionId !== undefined && t.sessionId !== own) return { reason: "otherSession" };
  // Directly under `workspace/` is no session's and not shared.
  const folder = join(t.root, t.sessionId ?? "shared");
  if (!t.path.startsWith(folder + sep) && !(o.folder === true && t.path === folder)) return { reason: "outsideWorkspace" };
  // The folder is the open's root: it must be itself, not a link to another session's.
  const real = await realpath(folder).catch(() => undefined);
  if (real !== folder && !(o.folder === true && real === undefined)) return { reason: "linkedFolder" };
  return { root: folder, path: t.path };
}

/** An agent's source: beneath its own session's folder or `workspace/shared/`, that folder canonical. */
function workspaceSource(r: SourceRequest): Effect.Effect<FileSource, FinError> {
  return Effect.gen(function* () {
    const w = yield* Effect.promise(() => agentWorkspaceOf(ownSession(r.principal), r.projectDir, r.path));
    if ("reason" in w) return yield* Effect.fail(notAllowed(r.path, w.reason));
    return w;
  });
}

/** `r`'s source (module docs). */
export function resolveFileSource(r: SourceRequest): Effect.Effect<FileSource, FinError> {
  return Effect.gen(function* () {
    if (actsForAgent(r.principal)) return yield* workspaceSource(r);
    const abs = resolve(r.projectDir, r.path);
    // The folders' links are the host's own spelling of them; the file itself is never followed.
    const parent = yield* attempt(() => realpath(dirname(abs)));
    const file = join(parent, basename(abs));
    // Routed as `asset.probe` routes a path (`probe.ts` `routeOf`): a catalogued library file the
    // principal reaches is read through its library's root (the catalogue's offline and
    // placeholder refusals stand), else restricted or not is `rootsOf`'s answer alone.
    const route = yield* routeOf(r.principal, r.projects, r.projectId, file).pipe(Effect.catchIf((e) => e.code === "PATH_NOT_ALLOWED", () => Effect.fail(notAllowed(r.path, "outsideRoots"))));
    if (route.via === "library") {
      // The row is the file as the catalogue saw it: another size or mtime is another file (`FILE_CHANGED`),
      // as `open_for_read` refuses it. Hydration is the row's `hydrate` policy, applied by `routeOf`.
      const st = yield* attempt(() => lstat(file, { bigint: true }));
      if (Number(st.size) !== route.row.expect.size || String(st.mtimeNs) !== route.row.expect.mtimeNs) {
        return yield* Effect.fail(finError("FILE_CHANGED", `${r.path} changed since the library catalogued it`, { path: r.path }, "scan the library's folder, then try again"));
      }
      return { root: route.row.root, path: file, expect: { size: route.row.expect.size } };
    }
    return route.via === "plain" ? { root: parent, path: file } : { root: route.root, path: file };
  });
}

/** The run's input of `source`, if the command `accepts` its type (module docs). */
export function measureFileInput(source: FileSource, accepts: ReadonlyArray<string>): Effect.Effect<FileInput, FinError> {
  return Effect.flatMap(
    attempt(() => pluginFileMeasure(source.root, source.path, [...accepts])),
    (input) =>
      // The bytes measured are those of the file opened: a catalogued file that is not the size its row says changed after the check.
      source.expect !== undefined && input.bytes !== source.expect.size
        ? Effect.fail(finError("FILE_CHANGED", `${source.path} changed since the library catalogued it`, { path: source.path }, "scan the library's folder, then try again"))
        : Effect.succeed(input),
  );
}

/** Copies `source` into the job's `inDir` exactly as `input` declares it (the kind's `prepare`). */
export function stageFileInput(source: FileSource, inDir: string, input: FileInput, accepts: ReadonlyArray<string>): Effect.Effect<void, FinError> {
  return attempt(() => pluginFileStage(source.root, source.path, inDir, input, [...accepts]));
}

/** The input's location in a job's `host` state (`SubmitSpec.host` of `fileSubmit`), when it holds one. */
export function locationOf(host: unknown): FileSource | undefined {
  const s = (host as { location?: unknown } | null | undefined)?.location as Partial<FileSource> | undefined;
  return typeof s?.root === "string" && typeof s.path === "string" ? { root: s.root, path: s.path } : undefined;
}
