// A file command's input (8L Task 4, Decision 4; owner answer 1): a server-side location,
// resolved where the server reads it, measured at submit and copied into the job's `in/<name>`
// by the host before the plugin's process starts, so the plugin never sees a source path.
// - A person's source is what `asset.probe` reads for a person: a path relative to the project
//   folder or an absolute one, its folders' links resolved (the host's own spelling of them), the
//   file itself opened with no link (fin-node `pluginFileMeasure`).
// - An agent's (`agent`, `mcp`) is only a file under its workspace: `workspace/<its session>/…`
//   or `workspace/shared/…` (agent §5.6), opened confined beneath the canonical `workspace/`
//   with no link at any component, as `place.ts` step 1 opens a file to place; anything else,
//   another session's folder included, is `PATH_NOT_ALLOWED`.
// The source then needs an extension of one of the command's `accepts` (`FILE_TYPE_REFUSED
// {accepts}`) and at most 2 GiB (`FILE_INPUT_TOO_LARGE {max}`); measured, it is the run's
// `FileInput` (`name`, `mediaType`, `bytes`, `blake3`). The kind's `prepare` stages it
// (`stageFileInput`), refusing a source that is no longer those bytes. The source location is
// the host's own: it travels in the job's `host` state, never in its params.
import { realpath } from "node:fs/promises";
import { basename, dirname, join, resolve, sep } from "node:path";
import { actsForAgent, type FinError, isAgentSession, type JobOwner } from "@finisher/contracts";
import type { FileInput } from "@finisher/core-types";
import { pluginFileMeasure, pluginFileStage } from "@finisher/fin-node";
import { Effect } from "effect";
import { attempt, finError } from "../../errors.ts";
import { workspaceTarget } from "../../agent/workspace/place.ts";

/** Where an input's file lies: the canonical folder it is opened beneath, and the file below it. */
export interface FileSource {
  readonly root: string;
  readonly path: string;
}

export interface SourceRequest {
  /** Who names the file: an agent's (or MCP client's) is confined to its workspace. */
  readonly principal: Pick<JobOwner, "kind" | "id">;
  /** The project's folder as the registry opened it. */
  readonly projectDir: string;
  /** Absolute, or relative to the project folder. */
  readonly path: string;
}

const notAllowed = (path: string, reason: string): FinError =>
  finError("PATH_NOT_ALLOWED", `${path} is not a file this caller may import from`, { path, reason }, "name a file under your workspace (workspace/<session>/… or workspace/shared/…)");

/** `r`'s source (module docs). */
export function resolveFileSource(r: SourceRequest): Effect.Effect<FileSource, FinError> {
  return Effect.gen(function* () {
    if (actsForAgent(r.principal)) {
      const t = yield* Effect.promise(() => workspaceTarget(r.projectDir, r.path));
      if (t === undefined) return yield* Effect.fail(notAllowed(r.path, "outsideWorkspace"));
      // `workspace/<session>/…` is that session's alone: an agent's own, never an MCP client's.
      const own = isAgentSession(r.principal) ? r.principal.id : undefined;
      if (t.sessionId !== undefined && t.sessionId !== own) return yield* Effect.fail(notAllowed(r.path, "otherSession"));
      // Directly under `workspace/` is no session's and not shared.
      if (t.sessionId === undefined && !t.path.startsWith(join(t.root, "shared") + sep)) return yield* Effect.fail(notAllowed(r.path, "outsideWorkspace"));
      return { root: t.root, path: t.path };
    }
    const abs = resolve(r.projectDir, r.path);
    // The folders' links are the host's own spelling of them; the file itself is never followed.
    const root = yield* attempt(() => realpath(dirname(abs)));
    return { root, path: join(root, basename(abs)) };
  });
}

/** The run's input of `source`, if the command `accepts` its type (module docs). */
export function measureFileInput(source: FileSource, accepts: ReadonlyArray<string>): Effect.Effect<FileInput, FinError> {
  return attempt(() => pluginFileMeasure(source.root, source.path, [...accepts]));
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
