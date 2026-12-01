// Frames held from agents (#365; owner decision 2026-11-26; agent spec §4.4): where a look's
// frames go while the owner's `agents.frames` withholds frames for its project.
//
// - **Where:** `<server-data>/media/held-frames/<projectId>/` (the id in lower case), never
//   `workspace/shared/look/`. Server data is outside every agent root and read grant: the
//   `agent` profile reads the project folder, the libraries, the toolchains and its own session
//   files, and denies reads of server data whole (`fin_sandbox::profile::agent`,
//   `agent_deny_read`) — once that profile ships (`fin_sandbox::READY` has no `agent` row yet,
//   so today agent sessions run unconfined); the hook profile denies it too; Finisher's
//   unconfined file-tool guard refuses that same list (`cliHome.protected`); the built-in loop's
//   frame reader opens frames under `workspace/<session>/` and `workspace/shared/` only
//   (`tool-images.ts`); and a Claude Code session whose frames are withheld also gets `Read` deny
//   rules for this root (`cli/frames.ts`), defence in depth until agent sessions are sandboxed.
//   Each folder below server data is made here, owner only (a looser one is tightened), and a
//   link at any of them is refused; a failure there names no path (the server log does).
// - **Decided at write time** (the job's `onSucceeded`, `media.look.ts`): the setting as it is
//   when the frames are moved, so a look submitted just before the owner turned frames off lands
//   here. Frames written here stay here whatever the setting becomes later: nothing moves them to
//   the workspace, and the built-in loop never shows them (its reader does not open this folder).
//   A rerun after a crash keeps each frame the earlier run moved where it went.
// - **Who reads them:** the server, and people through the look's answer (its absolute paths, as
//   for every look; a person's own `fin look --out` writes where they ask). An agent's answers
//   never name them: `media.look`'s answer and the `jobs.*` views of a look job blank the `file`
//   of every frame below this root for an agent caller (`hideHeldFiles`, by the path, whatever
//   the setting is now), so no routine answer carries server data's location to a provider.
// - **`--out`:** an agent's look naming a folder (an agent or MCP principal, or a person's
//   principal from an agent session's process, `media/look.ts`) is refused (`EXPORT_DESTINATION
//   {reason: framesWithheld}`) while frames are withheld: at the request, and again when the
//   frames are moved (the job's owner, or the `agentOut` mark the request left in its host state).
// - **Kept** [`HELD_FRAMES_KEEP_MS`] (as `workspace/shared/look/` files are by `workspace.gc`):
//   older files are removed after each held look of the project and at the server's start.
import { chmod, lstat, mkdir, readdir, realpath, unlink } from "node:fs/promises";
import { join } from "node:path";
import { FinError, type JobView } from "@finisher/contracts";
import { framesPolicy } from "../agent/settings.ts";
import type { AgentOrigin } from "../connections.ts";
import { finError } from "../errors.ts";
import { inside } from "./destination.ts";
import type { HeadHost } from "./head-host.ts";
import { realPathNative } from "../real-path.ts";

/** Whether the owner's `agents.frames` withholds frames for `projectId` now (fails closed, `agent/settings.ts`). */
export const framesHeld = (serverData: string, projectId: string): boolean => !framesPolicy(serverData, projectId).send;

/** Below server data: the held frames' root, one folder per project. */
export const HELD_FRAMES_DIR = ["media", "held-frames"] as const;

/** How long a held frame is kept (seven days, as a `workspace/shared/look/` file). */
export const HELD_FRAMES_KEEP_MS = 7 * 24 * 60 * 60 * 1000;

/** A project id as credentials name one (`auth/credentials.ts`): it names a folder here. */
const PROJECT_ID = /^[0-9A-Za-z_-]{1,64}$/;

/** `<server-data>/media/held-frames`. */
export const heldFramesRoot = (serverData: string): string => join(serverData, ...HELD_FRAMES_DIR);

/** `<server-data>/media/held-frames/<projectId, lower case>`; `JOB_FAILED` for an id that cannot name a folder. */
export function heldFramesDir(serverData: string, projectId: string): string {
  if (!PROJECT_ID.test(projectId)) throw finError("JOB_FAILED", "the project id cannot name a folder for its held frames", {});
  return join(heldFramesRoot(serverData), projectId.toLowerCase());
}

/** `JOB_FAILED {reason}` for the held folder, naming no path (a job's error reaches its owner, an agent too); the path goes to the server log. */
function heldFolderFailed(reason: "heldFramesUnsafe" | "heldFramesIo", path: string, why: string): FinError {
  process.stderr.write(`finisherd: the held-frames folder ${JSON.stringify(path)} cannot be used: ${why}\n`);
  return finError(
    "JOB_FAILED",
    reason === "heldFramesUnsafe" ? "a held-frames folder in the server's data is not a private plain folder" : "the held-frames folder in the server's data cannot be made or read",
    { reason, ...(reason === "heldFramesIo" ? { cause: why } : {}) },
    "check the server's data folder (the server log names the path)",
  );
}

/**
 * The project's held-frames folder, resolved: `media/`, `held-frames/` and the project's folder
 * below server data (resolved itself) are each made owner only (0700) if missing, and each must
 * then be a folder of this account, not a link (`JOB_FAILED {reason: heldFramesUnsafe}`: nothing
 * is written through a link planted there); one found with looser permissions is tightened to
 * 0700 (POSIX; Windows keeps server data's own ACL). Any other file system error is `JOB_FAILED
 * {reason: heldFramesIo, cause: <errno code>}`. Neither names a path (the server log does).
 */
export async function heldLookDestination(serverData: string, projectId: string): Promise<string> {
  heldFramesDir(serverData, projectId);
  const name = projectId.toLowerCase();
  let dir = serverData;
  try {
    dir = await realpath(serverData);
    for (const part of [...HELD_FRAMES_DIR, name]) {
      dir = join(dir, part);
      await mkdir(dir, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
        if (e.code !== "EEXIST") throw e;
      });
      const st = await lstat(dir);
      if (st.isSymbolicLink() || !st.isDirectory()) return Promise.reject(heldFolderFailed("heldFramesUnsafe", dir, "not a plain folder"));
      if (process.platform === "win32") continue;
      if (process.getuid !== undefined && st.uid !== process.getuid()) return Promise.reject(heldFolderFailed("heldFramesUnsafe", dir, `owned by uid ${st.uid}`));
      if ((st.mode & 0o777) !== 0o700) await chmod(dir, 0o700);
    }
  } catch (e) {
    if (e instanceof FinError) throw e;
    const code = (e as { code?: unknown }).code;
    throw heldFolderFailed("heldFramesIo", dir, typeof code === "string" ? code : String(e));
  }
  return dir;
}

/** The held-frames root as given and as resolved (server data may be reached through a link), each once. */
export function heldFramesRoots(serverData: string): string[] {
  let real: string | undefined;
  try {
    real = realPathNative(serverData);
  } catch {
    real = undefined;
  }
  return [...new Set([heldFramesRoot(serverData), ...(real === undefined ? [] : [heldFramesRoot(real)])])];
}

/** Whether `file` lies below one of `roots` (each a held-frames root). */
const isHeld = (file: unknown, roots: readonly string[]): boolean => typeof file === "string" && roots.some((r) => inside(file, r));

/**
 * A look's result (`LookResult`, `frames[].file`) with the `file` of every frame below a
 * held-frames root blanked (`""`): what an agent caller is answered (module docs). Anything else
 * is answered as it is.
 */
export function hideHeldFiles<T>(result: T, roots: readonly string[]): T {
  const frames = (result as { frames?: unknown } | null | undefined)?.frames;
  if (!Array.isArray(frames) || !frames.some((f) => isHeld((f as { file?: unknown } | null)?.file, roots))) return result;
  return { ...result, frames: frames.map((f) => (isHeld((f as { file?: unknown }).file, roots) ? { ...(f as object), file: "" } : f)) };
}

/** A job's view with `hideHeldFiles` applied to a `media.look` job's result. */
export function hideHeldView(view: JobView, roots: readonly string[]): JobView {
  return view.kind === "media.look" && view.result !== undefined ? { ...view, result: hideHeldFiles(view.result, roots) } : view;
}

/**
 * A look's host state (`media/look.ts`): the head its handler read (`HeadHost`, #688) and, for a
 * look from an agent naming a folder, `agentOut`: the job refuses its folder too if frames are
 * withheld by then.
 */
export interface LookHost extends HeadHost {
  readonly agentOut?: true;
}

/** Whether a job's host state marks an agent's folder ([`LookHost`]'s `agentOut`). */
export const isAgentOut = (host: unknown): boolean => (host as { agentOut?: unknown } | null | undefined)?.agentOut === true;

/**
 * `EXPORT_DESTINATION {reason: framesWithheld}`: an agent named a folder for frames that are
 * withheld from agents. `origin`: the agent session's process the request came from, or a peer
 * that could not be checked (its own words: it may be a person's program).
 */
export function heldOutRefused(dir: string, origin?: AgentOrigin): FinError {
  const unchecked = origin !== undefined && !("session" in origin);
  return finError(
    "EXPORT_DESTINATION",
    unchecked
      ? `frames are withheld from agents for this project (the owner's agents.frames), and this request came from a local process that could not be told apart from an agent's (${origin.unverified}), so it cannot write them to a folder it names`
      : "frames are withheld from agents for this project (the owner's agents.frames), so an agent cannot write them to a folder it names",
    { dir, reason: "framesWithheld", ...(origin === undefined ? {} : "session" in origin ? { session: origin.session } : { cause: origin.unverified }) },
    unchecked ? "look without --out, or ask from the Finisher app or the server's console" : "look without --out: the frames are kept where agents cannot read them",
  );
}

/**
 * Removes the regular files older than `keepMs` from the held folder of `projectId`, or of every
 * project, and answers how many went. The folders stay (a look may be moving frames into one).
 * Never throws: a file or folder that cannot be read or removed is left for the next sweep.
 *
 * Links: the root and each project folder must be plain folders (`lstat`) before they are read,
 * and a project folder is checked again after its listing, so a folder swapped for a link is
 * skipped; only regular files are removed. A swap between that check and an `unlink` remains a
 * window, which only a process of the server's own account can use (server data is owner only):
 * an unconfined agent shell is one, until agent sessions are sandboxed (agent spec §4.4).
 */
export async function sweepHeldFrames(serverData: string, opts: { readonly projectId?: string; readonly now?: number; readonly keepMs?: number } = {}): Promise<number> {
  const root = heldFramesRoot(serverData);
  const before = (opts.now ?? Date.now()) - (opts.keepMs ?? HELD_FRAMES_KEEP_MS);
  const plainDir = async (d: string): Promise<boolean> => {
    const st = await lstat(d);
    return st.isDirectory() && !st.isSymbolicLink();
  };
  let projects: string[];
  try {
    if (!(await plainDir(root))) return 0;
    projects = opts.projectId === undefined ? await readdir(root) : [heldFramesDir(serverData, opts.projectId).slice(root.length + 1)];
  } catch {
    return 0;
  }
  let removed = 0;
  for (const p of projects) {
    const dir = join(root, p);
    let names: string[];
    try {
      if (!(await plainDir(dir))) continue;
      names = await readdir(dir);
      if (!(await plainDir(dir))) continue;
    } catch {
      continue;
    }
    for (const n of names) {
      const file = join(dir, n);
      try {
        const st = await lstat(file);
        if (!st.isFile() || st.mtimeMs >= before) continue;
        await unlink(file);
        removed++;
      } catch {
        // Gone meanwhile, or not removable: the next sweep tries again.
      }
    }
  }
  return removed;
}
