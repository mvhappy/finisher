// Frames held from agents (#365; owner decision 2026-11-26; agent spec §4.4): where a look's
// frames go while the owner's `agents.frames` withholds frames for its project.
//
// - **Where:** `<server-data>/media/held-frames/<projectId>/` (the id in lower case), never
//   `workspace/shared/look/`. Server data is outside every agent root and read grant: the
//   `agent` profile reads the project folder, the libraries, the toolchains and its own session
//   files, and denies reads of server data whole (`fin_sandbox::profile::agent`,
//   `agent_deny_read`); the hook profile denies it too; Finisher's unconfined file-tool guard
//   refuses that same list (`cliHome.protected`); the built-in loop's frame reader opens frames
//   under `workspace/<session>/` and `workspace/shared/` only (`tool-images.ts`); and a Claude
//   Code session whose frames are withheld also gets `Read` deny rules for this root
//   (`cli/frames.ts`), defence in depth while agent sessions are not yet sandboxed.
// - **Decided at write time** (the job's `onSucceeded`, `media.look.ts`): the setting as it is
//   when the frames are moved, so a look submitted just before the owner turned frames off lands
//   here. Frames written here stay here whatever the setting becomes later: nothing moves them to
//   the workspace, and the built-in loop never shows them (its reader does not open this folder).
// - **Who reads them:** the server, and people through the look's answer (its absolute paths, as
//   for every look; a person's own `fin look --out` writes where they ask). An agent's answer
//   names the same paths, which its tools are kept from (above) — the residuals are agent spec
//   §4.4's.
// - **`--out`:** an agent's or MCP principal's look (or one from an agent session's process,
//   `media/look.ts`) naming a folder is refused (`EXPORT_DESTINATION {reason: framesWithheld}`)
//   while frames are withheld: at the request, and again when the frames are moved.
// - **Kept** [`HELD_FRAMES_KEEP_MS`] (as `workspace/shared/look/` files are by `workspace.gc`):
//   older files are removed after each held look of the project and at the server's start.
import { lstat, mkdir, readdir, realpath, unlink } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { framesPolicy } from "../agent/settings.ts";
import { finError } from "../errors.ts";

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

/** The project's held-frames folder, made (owner only) if need be and resolved. */
export async function heldLookDestination(serverData: string, projectId: string): Promise<string> {
  const dir = heldFramesDir(serverData, projectId);
  await mkdir(dir, { recursive: true, mode: 0o700 });
  return realpath(dir);
}

/** `EXPORT_DESTINATION {reason: framesWithheld}`: an agent named a folder for frames that are withheld from agents. */
export const heldOutRefused = (dir: string): FinError =>
  finError(
    "EXPORT_DESTINATION",
    "frames are withheld from agents for this project (the owner's agents.frames), so an agent cannot write them to a folder it names",
    { dir, reason: "framesWithheld" },
    "look without --out: the frames are kept where agents cannot read them",
  );

/**
 * Removes the regular files older than `keepMs` from the held folder of `projectId`, or of every
 * project, and answers how many went. The folders stay (a look may be moving frames into one).
 * Never throws: a file or folder that cannot be read or removed is left for the next sweep.
 */
export async function sweepHeldFrames(serverData: string, opts: { readonly projectId?: string; readonly now?: number; readonly keepMs?: number } = {}): Promise<number> {
  const root = heldFramesRoot(serverData);
  const before = (opts.now ?? Date.now()) - (opts.keepMs ?? HELD_FRAMES_KEEP_MS);
  let projects: string[];
  try {
    projects = opts.projectId === undefined ? await readdir(root) : [heldFramesDir(serverData, opts.projectId).slice(root.length + 1)];
  } catch {
    return 0;
  }
  let removed = 0;
  for (const p of projects) {
    const dir = join(root, p);
    let names: string[];
    try {
      if (!(await lstat(dir)).isDirectory()) continue;
      names = await readdir(dir);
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
