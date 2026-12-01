// A plugin command's `data` too large to answer inline, written for the agent that asked (8J
// Task 3, Decision 5; spec fc §6.3 M3): `workspace/<sessionId>/plugin-data/<name>.json` in the
// session's own workspace, answered as a workspace-relative path the agent reads in parts
// (`workspace_read`). The host writes it, never the session:
// - **Where:** the session's workspace folder resolved (a `workspace/` the user put on another
//   disk is followed), then `plugin-data/` below it, which must be a real folder (a link the
//   session put there is never followed: the spill is refused) whose resolved path is the
//   workspace's own `plugin-data`;
// - **How:** temp-then-rename in that folder (a reader never sees half a file), the temp
//   created exclusively (`wx`, so a link planted at its name is not followed), the file made
//   read-only (0o444) before the rename; the workspace tools refuse to write below
//   `plugin-data/` (`workspace-tools.ts`), so the built-in agent cannot change it either;
// - **How much:** `plugin-data/` holds at most a quarter of the session's workspace limit
//   (`PLUGIN_DATA_SHARE`; `WORKSPACE_MAX`, 256 MiB, as the workspace tools count it): a spill that
//   would pass that share first removes the oldest spills (by when they were written), so the
//   agent, which cannot remove them, always keeps three quarters for its own files and the newest
//   spills stay readable. One that would still pass the share, or the whole limit, is not written
//   (`full`). The same data written again under its name (a job's view after its run) is not
//   written twice;
// - **Until when:** collected with the session's folder by `workspace gc` (a session file like
//   any other, `gc.ts`).
// Residual (as the workspace tools'): Node has no `renameat`, so a folder swapped for a link
// between the check and the rename is not seen.
import { randomBytes } from "node:crypto";
import { chmod, lstat, mkdir, readdir, readFile, realpath, rename, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { WORKSPACE_DIR } from "@finisher/contracts";
import { PLUGIN_DATA_DIR, WORKSPACE_MAX, workspaceBytes } from "../builtin/workspace-tools.ts";

export { PLUGIN_DATA_DIR };

/** A spill as the answer carries it: the file, relative to the session's workspace, and its size. */
export interface Spilled {
  readonly file: string;
  readonly bytes: number;
}

/** Why nothing was written: the workspace would pass its limit, or the folder is not the host's to write (a link, an I/O error). */
export type NotSpilled = "full" | "refused";

/** The session's workspace folder in its project's folder (`agent/sandbox.ts`). */
export const sessionWorkspace = (projectDir: string, sessionId: string): string => join(projectDir, WORKSPACE_DIR, sessionId);

/** The share of the workspace limit `plugin-data/` may hold (module docs). */
export const PLUGIN_DATA_SHARE = 0.25;

/** The spills in `dir` (the host's: no temp, no link), oldest first. */
async function spills(dir: string): Promise<Array<{ readonly path: string; readonly size: number; readonly at: number }>> {
  const out: Array<{ path: string; size: number; at: number }> = [];
  for (const e of await readdir(dir, { withFileTypes: true })) {
    if (!e.isFile() || e.name.startsWith(".")) continue;
    const st = await lstat(join(dir, e.name));
    out.push({ path: join(dir, e.name), size: st.size, at: st.mtimeMs });
  }
  return out.sort((a, b) => a.at - b.at || a.path.localeCompare(b.path));
}

/** A file name part from `t`: `[a-z0-9-]`, at most 64 (a command's name already is). */
export const spillPart = (t: string): string => t.toLowerCase().replace(/[^a-z0-9-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64) || "data";

/**
 * Writes `json` as `plugin-data/<name>.json` in `workspace` (module docs). `name` is a file name
 * part (`spillPart`); a file of that name is replaced (the same run's data, written again).
 */
export async function writeSpill(workspace: string, name: string, json: string, limits: { readonly workspaceMax?: number } = {}): Promise<Spilled | NotSpilled> {
  const bytes = Buffer.from(json, "utf8");
  try {
    await mkdir(workspace, { recursive: true, mode: 0o700 });
    const root = await realpath(workspace);
    const dir = join(root, PLUGIN_DATA_DIR);
    await mkdir(dir, { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
      if (e.code !== "EEXIST") throw e;
    });
    const st = await lstat(dir);
    if (!st.isDirectory() || st.isSymbolicLink() || (await realpath(dir)) !== dir) return "refused";
    const rel = `${PLUGIN_DATA_DIR}/${name}.json`;
    const dest = join(dir, `${name}.json`);
    const before = await lstat(dest).then((s) => (s.isFile() ? s.size : 0), () => 0);
    if (before === bytes.length && (await readFile(dest).then((b) => b.equals(bytes), () => false))) return { file: rel, bytes: bytes.length };
    const max = limits.workspaceMax ?? WORKSPACE_MAX;
    const share = Math.floor(max * PLUGIN_DATA_SHARE);
    if (bytes.length > share) return "full";
    const held = (await spills(dir)).filter((f) => f.path !== dest);
    let heldBytes = held.reduce((n, f) => n + f.size, 0);
    for (const f of held) {
      if (heldBytes + bytes.length <= share) break;
      // Read-only (0o444): Windows refuses to remove it so.
      await chmod(f.path, 0o644);
      await rm(f.path, { force: true });
      heldBytes -= f.size;
    }
    if ((await workspaceBytes(root)) - before + bytes.length > max) return "full";
    const tmp = join(dir, `.${randomBytes(6).toString("hex")}.tmp`);
    try {
      await writeFile(tmp, bytes, { flag: "wx", mode: 0o600 });
      await chmod(tmp, 0o444);
      await rename(tmp, dest);
    } catch (e) {
      await rm(tmp, { force: true });
      throw e;
    }
    return { file: rel, bytes: bytes.length };
  } catch {
    // Fails closed: nothing is written where the host cannot vouch for it.
    return "refused";
  }
}
