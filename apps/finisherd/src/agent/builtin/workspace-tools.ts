// The built-in agent's workspace file tools (plan 7A Decision 12; spec §4.3): `workspace_read`,
// `workspace_write` and `workspace_list`, confined to `workspace/<sessionId>/`.
//
// - **Paths** are relative, never absolute, never `..`; the real path (symlinks resolved;
//   case-folded on Windows and on macOS, whose volumes are case-insensitive by default) must
//   stay under the workspace's real path, else `PATH_NOT_ALLOWED`. On Windows a name holding a
//   `:` (a file's stream, `x.key::$DATA`) is refused too (#592). A link inside the workspace
//   that points out of it (to `<server-data>/auth/local.key`, say) is refused like any other
//   path outside.
// - **Sizes:** a read returns at most 256 KiB; a file is at most 8 MiB; a session's workspace at
//   most 256 MiB.
// - **`plugin-data/`** is the host's (8J Task 3, `agent/workspace/spill.ts`): a plugin command's
//   spilled `data`, read-only; a write below it is `PATH_NOT_ALLOWED {reason: hostWritten}`.
// - **Writes** are temp-then-rename in the target's folder (arch §6.7), so a reader never sees
//   half a file; `create` refuses an existing file, `append` rewrites the whole file.
// - **What the rules decided on** (`WorkspaceLimits.opened`, #589 gap 3, review B1; spec agent
//   §7.4): a call the path rules resolved runs on that entry or not at all. The decision took the
//   real path and, as it spelled it, the entry's own identity and its nearest existing folder's
//   (`path-identity.ts`: `lstat`, so a link is never followed). The tool's own resolved path must
//   be that real path (compared as the OS folds names, `foldFor`); then a read opens the file and
//   compares the open handle's identity (`dev:ino` as bigint; on Windows the volume serial and the
//   file index Node reports) with the decided one, so a link or a hard link put there after the
//   decision is refused, never read; an append reads the old content through such a handle too;
//   a write, right before its rename, requires its folder's real path to be the decided one's and
//   the decided anchor folder to be still there by its identity, no link; a listing requires its
//   folder to be the decided entry by identity (`lstat`). A mismatch, an identity the decision
//   could not take, or one of 0 or all ones, is `CONFLICT {reason: targetChanged}`: retry, and the
//   call is decided again on the entry as it is now. *Residual:* Node has no `renameat` and no
//   listing by handle, so a folder swapped between that last check and a write's rename, or a
//   listing's read, is not seen.
// - **Read handles** (#676): a read, and an append's read of the old content, open the file
//   `O_RDONLY | O_NONBLOCK | O_NOFOLLOW` (`openRegular`), so a FIFO swapped in after the stat
//   never holds the call until something writes it, and a link swapped in at the last component
//   fails `ELOOP` (`CONFLICT {reason: targetChanged}`) instead of being followed (so does a socket's
//   `ENXIO`, `EOPNOTSUPP` on macOS, or a file gone, `ENOENT`, when the call is bound); the handle must then be a regular file (`targetChanged` when the decision bound an identity, else `USAGE`:
//   not a file). Windows has neither flag (a plain `"r"`; it has no FIFOs a path can name, and a
//   bound call's identity check still refuses a swapped link).
import { randomBytes } from "node:crypto";
import { type BigIntStats, constants } from "node:fs";
import { chmod, type FileHandle, lstat, mkdir, open, readdir, realpath, rename, rm, stat, writeFile } from "node:fs/promises";
import { constants as osConstants } from "node:os";
import { basename, dirname, isAbsolute, join, sep } from "node:path";
import { finError } from "../../errors.ts";
import { foldFor } from "../cli-kernel.ts";
import { type Decided, identity } from "../path-identity.ts";
import type { ToolOutcome } from "../runtime-deps.ts";
import { pathFree } from "./path-free.ts";

export const WORKSPACE_TOOLS = ["workspace_read", "workspace_write", "workspace_list"] as const;
export type WorkspaceToolName = (typeof WORKSPACE_TOOLS)[number];

export const READ_MAX = 256 * 1024;
export const FILE_MAX = 8 * 1024 * 1024;
export const WORKSPACE_MAX = 256 * 1024 * 1024;
const LIST_MAX = 1000;
/** The host-written folder of a session's workspace (`agent/workspace/spill.ts`): never the tools' to write. */
export const PLUGIN_DATA_DIR = "plugin-data";

export interface WorkspaceLimits {
  readonly readMax?: number;
  readonly fileMax?: number;
  readonly workspaceMax?: number;
  /** Compare paths case-insensitively (default: on Windows and macOS). */
  readonly fold?: boolean;
  /** What the rules decided on (module docs, `path-identity.ts`): the call runs on that entry or is refused. */
  readonly opened?: Decided;
}

const notAllowed = (path: string, reason: string) =>
  finError("PATH_NOT_ALLOWED", `${path}: the workspace tools reach this session's workspace only`, { path, reason }, "name a path relative to the workspace, without `..`");

/** The normalised segments of a relative path; `PATH_NOT_ALLOWED` for an absolute one or `..`. */
export function segments(path: unknown, platform: NodeJS.Platform = process.platform): string[] {
  if (typeof path !== "string") throw finError("USAGE", "path must be a string", {});
  if (path.includes("\0")) throw notAllowed(path, "nul");
  // Windows forms too, on every OS: `C:\x`, `C:x`, `\\server\x`, `\x`.
  if (isAbsolute(path) || /^[A-Za-z]:/.test(path) || path.startsWith("\\") || path.startsWith("/")) throw notAllowed(path, "absolute");
  const parts = path.split(/[\\/]+/).filter((p) => p !== "" && p !== ".");
  if (parts.some((p) => p === "..")) throw notAllowed(path, "dotdot");
  // On Windows a `:` names a file's stream (`x::$DATA`), never a plain file (#592).
  if (platform === "win32" && parts.some((p) => p.includes(":"))) {
    throw finError("PATH_NOT_ALLOWED", `${path}: on Windows a name with ":" names a file's stream`, { path, reason: "stream" }, "name the path without a colon");
  }
  return parts;
}

const fold = (p: string, on: boolean) => (on ? p.toLowerCase() : p);
const folds = (l: WorkspaceLimits) => l.fold ?? (process.platform === "win32" || process.platform === "darwin");

const changed = (rel: string) =>
  finError("CONFLICT", `${rel || "."} changed while this call was decided: it is not the file the rules decided on`, { path: rel, reason: "targetChanged" }, "retry this call: it is decided again on the file as it is now");

/** Whether two real paths name one entry as the OS compares names (`foldFor`). */
const samePath = (a: string, b: string) => foldFor(process.platform)(a) === foldFor(process.platform)(b);

/** Throws `targetChanged` unless the tool's resolved path is the decided one (module docs). */
function atDecided(real: string, l: WorkspaceLimits, rel: string): void {
  if (l.opened !== undefined && !samePath(real, l.opened.path)) throw changed(rel);
}

/** Throws `targetChanged` unless `st` is the decided entry by its identity (module docs). */
function isDecided(st: BigIntStats, l: WorkspaceLimits, rel: string): void {
  if (l.opened !== undefined && (l.opened.id === undefined || identity(st) !== l.opened.id)) throw changed(rel);
}

// Where the platform has them (not on Windows: there `fs.constants` lacks both, so a plain "r").
const { O_RDONLY, O_NONBLOCK, O_NOFOLLOW } = constants;
const READ_FLAGS: number | string = O_NONBLOCK !== undefined && O_NOFOLLOW !== undefined ? O_RDONLY | O_NONBLOCK | O_NOFOLLOW : "r";
// A socket's open fails `ENXIO` on Linux; macOS answers `EOPNOTSUPP` (102), which libuv does not name
// (`code` is "Unknown system error -102"), so there it is matched by number.
const isSocketOpen = (e: NodeJS.ErrnoException): boolean => e.code === "ENXIO" || (process.platform === "darwin" && e.errno === -osConstants.errno.EOPNOTSUPP);

/**
 * `real` opened for reading without blocking or following a last link, held to a regular file
 * and to the decided one (module docs, "Read handles"): the handle and its `fstat`.
 */
async function openRegular(real: string, l: WorkspaceLimits, rel: string): Promise<{ readonly fh: FileHandle; readonly st: BigIntStats }> {
  let fh: FileHandle;
  try {
    fh = await open(real, READ_FLAGS);
  } catch (e) {
    const err = e as NodeJS.ErrnoException;
    const code = err.code;
    // A link put at the last component since the path was resolved.
    if (code === "ELOOP") throw changed(rel);
    // A socket (`ENXIO`, macOS `EOPNOTSUPP`) or nothing (`ENOENT`) where the stat saw a file: the decided file is gone;
    // unbound, a socket is no file and a vanished file keeps its error.
    if (isSocketOpen(err)) throw l.opened === undefined ? notAFile(rel) : changed(rel);
    if (code === "ENOENT" && l.opened !== undefined) throw changed(rel);
    throw e;
  }
  try {
    const st = await fh.stat({ bigint: true });
    if (!st.isFile()) throw l.opened === undefined ? notAFile(rel) : changed(rel);
    isDecided(st, l, rel);
    return { fh, st };
  } catch (e) {
    await fh.close();
    throw e;
  }
}

const notAFile = (rel: string) => finError("USAGE", `${rel} is not a file`, { path: rel });

/** The old content of an appended file, through a handle held to the (decided) regular file (module docs). */
async function oldContent(real: string, l: WorkspaceLimits, rel: string): Promise<Buffer> {
  const { fh } = await openRegular(real, l, rel);
  try {
    return await fh.readFile();
  } finally {
    await fh.close();
  }
}

/** Throws `targetChanged` unless the write's folder is the decided one and its anchor is still there, no link (module docs). */
async function inDecidedFolder(parent: string, real: string, l: WorkspaceLimits, rel: string): Promise<void> {
  const o = l.opened;
  if (o === undefined) return;
  if (!samePath(join(parent, basename(real)), o.path) || o.anchor === undefined) throw changed(rel);
  const a = await lstat(o.anchor.path, { bigint: true }).catch(() => undefined);
  if (a === undefined || a.isSymbolicLink() || !a.isDirectory() || identity(a) !== o.anchor.id) throw changed(rel);
  if (!samePath(await realpath(o.anchor.path).catch(() => ""), o.anchor.path)) throw changed(rel);
}

function inside(real: string, root: string, on: boolean): boolean {
  const r = fold(real, on);
  const base = fold(root, on);
  return r === base || r.startsWith(base.endsWith(sep) ? base : base + sep);
}

/** The real path of `p`: its deepest existing ancestor resolved, the rest appended. */
async function realOf(p: string): Promise<string> {
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      return join(await realpath(cur), ...rest.reverse());
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
      const parent = dirname(cur);
      if (parent === cur) return p;
      rest.push(cur.slice(parent.length).replace(/^[\\/]+/, ""));
      cur = parent;
    }
  }
}

/** The confined real path of `path` under `root` (both resolved). */
export async function confine(path: unknown, root: string, limits: WorkspaceLimits = {}): Promise<{ real: string; root: string; rel: string }> {
  const parts = segments(path);
  const on = folds(limits);
  await mkdir(root, { recursive: true });
  const realRoot = await realpath(root);
  const real = await realOf(join(realRoot, ...parts));
  if (!inside(real, realRoot, on)) throw notAllowed(String(path), "outside");
  return { real, root: realRoot, rel: parts.join("/") };
}

/** The bytes of the regular files below `dir` (no link followed): what the workspace limit counts. */
export async function workspaceBytes(dir: string): Promise<number> {
  let total = 0;
  for (const e of await readdir(dir, { withFileTypes: true }).catch(() => [])) {
    const p = join(dir, e.name);
    if (e.isDirectory()) total += await workspaceBytes(p);
    else if (e.isFile()) total += (await lstat(p)).size;
  }
  return total;
}

const str = (v: unknown, name: string): string => {
  if (typeof v !== "string") throw finError("USAGE", `${name} must be a string`, { field: name });
  return v;
};
const count = (v: unknown, name: string): number | undefined => {
  if (v === undefined) return undefined;
  if (typeof v !== "number" || !Number.isInteger(v) || v < 0) throw finError("USAGE", `${name} must be a whole number`, { field: name });
  return v;
};

async function read(args: Record<string, unknown>, root: string, l: WorkspaceLimits): Promise<ToolOutcome> {
  const { real, rel } = await confine(args.path, root, l);
  const max = l.readMax ?? READ_MAX;
  const offset = count(args.offset, "offset") ?? 0;
  const limit = Math.min(count(args.limit, "limit") ?? max, max);
  const st = await stat(real).catch(() => undefined);
  if (st === undefined) throw finError("NOT_FOUND", `${rel}: no such file in the workspace`, { path: rel });
  if (!st.isFile()) throw notAFile(rel);
  atDecided(real, l, rel);
  // Opened first, then held to a regular file and to the one the rules decided on (module docs).
  const { fh, st: held } = await openRegular(real, l, rel);
  try {
    const size = Number(held.size);
    const buf = Buffer.alloc(Math.max(0, Math.min(limit, size - offset)));
    const { bytesRead } = await fh.read(buf, 0, buf.length, offset);
    const end = offset + bytesRead;
    return { ok: true, output: { path: rel, size, offset, content: buf.subarray(0, bytesRead).toString("utf8"), ...(end < size ? { truncated: true, next: end } : {}) } };
  } finally {
    await fh.close();
  }
}

async function write(args: Record<string, unknown>, root: string, l: WorkspaceLimits): Promise<ToolOutcome> {
  const { real, root: realRoot, rel } = await confine(args.path, root, l);
  if (rel === "") throw finError("USAGE", "path names the workspace itself", {});
  // The real path's first part, so neither a spelling nor a link inside the workspace reaches it.
  const first = real.slice(realRoot.length).split(/[\\/]/).find((p) => p !== "") ?? "";
  if ((folds(l) ? first.toLowerCase() : first) === PLUGIN_DATA_DIR) {
    throw finError(
      "PATH_NOT_ALLOWED",
      `${rel}: ${PLUGIN_DATA_DIR}/ holds the plugin data the server wrote for this session, read-only`,
      { path: rel, reason: "hostWritten" },
      `read it with workspace_read; write your own files outside ${PLUGIN_DATA_DIR}/`,
    );
  }
  atDecided(real, l, rel);
  const content = str(args.content, "content");
  const mode = args.mode ?? "create";
  if (mode !== "create" && mode !== "overwrite" && mode !== "append") throw finError("USAGE", "mode must be create, overwrite or append", { mode });
  const existing = await lstat(real).catch(() => undefined);
  if (existing?.isDirectory()) throw finError("USAGE", `${rel} is a folder`, { path: rel });
  if (mode === "create" && existing !== undefined) throw finError("ALREADY_EXISTS", `${rel} already exists`, { path: rel }, "write it with mode overwrite or append");
  // A decided file that is no longer a regular file (swapped since): never written over, so an append never turns into an overwrite.
  if (l.opened?.id !== undefined && existing?.isFile() !== true) throw changed(rel);
  const before = existing?.isFile() ? existing.size : 0;
  const bytes = mode === "append" && existing?.isFile() ? Buffer.concat([await oldContent(real, l, rel), Buffer.from(content, "utf8")]) : Buffer.from(content, "utf8");
  const fileMax = l.fileMax ?? FILE_MAX;
  if (bytes.length > fileMax) throw finError("FILE_TOO_LARGE", `${rel} would be ${bytes.length} bytes; a workspace file is at most ${fileMax}`, { path: rel, size: bytes.length, limit: fileMax });
  const wsMax = l.workspaceMax ?? WORKSPACE_MAX;
  const used = await workspaceBytes(realRoot);
  if (used - before + bytes.length > wsMax) {
    throw finError("WORKSPACE_FULL", `the workspace would hold more than ${wsMax} bytes`, { used, limit: wsMax }, "remove files you no longer need, or keep outputs smaller");
  }
  await mkdir(dirname(real), { recursive: true });
  // The parent made: check again that nothing on the way out was a link made meanwhile.
  const parent = await realpath(dirname(real));
  if (!inside(parent, realRoot, folds(l))) throw notAllowed(rel, "outside");
  // The folder and name the rules decided on (module docs): a rename lands by name in its folder.
  await inDecidedFolder(parent, real, l, rel);
  const tmp = join(parent, `.${randomBytes(6).toString("hex")}.tmp`);
  try {
    await writeFile(tmp, bytes, { flag: "wx", mode: 0o600 });
    await replace(tmp, join(parent, basename(real)), rel);
  } catch (e) {
    await rm(tmp, { force: true });
    throw e;
  }
  return { ok: true, output: { path: rel, size: bytes.length, mode } };
}

/** How long a replace waits for a file another process holds open (Windows), in all. */
const HELD_WAIT_MS = [25, 50, 100, 200];

/**
 * `rename(tmp, dest)`. Windows cannot rename over a file another process holds open (an editor,
 * an indexer, antivirus: `EPERM`/`EACCES`/`EBUSY` from `MoveFileEx`); a short wait covers a
 * brief hold, then the write is `CONFLICT {reason: fileInUse}`, naming only the workspace path.
 */
async function replace(tmp: string, dest: string, rel: string): Promise<void> {
  for (let i = 0; ; i++) {
    try {
      return await rename(tmp, dest);
    } catch (e) {
      const code = (e as NodeJS.ErrnoException).code;
      if (process.platform !== "win32" || (code !== "EPERM" && code !== "EACCES" && code !== "EBUSY")) throw e;
      // A read-only file refuses the replace the same way: a POSIX rename replaces it (it needs
      // the folder's write right only), so here the attribute goes and the rename is tried again.
      const st = await stat(dest).catch(() => undefined);
      if (st !== undefined && (st.mode & 0o200) === 0 && i === 0) {
        await chmod(dest, st.mode | 0o200);
        continue;
      }
      if (i === HELD_WAIT_MS.length) {
        throw finError("CONFLICT", `${rel} is open in another program, so it cannot be replaced now`, { reason: "fileInUse", path: rel }, "write it again once the program holding it lets it go");
      }
      await new Promise((r) => setTimeout(r, HELD_WAIT_MS[i]));
    }
  }
}

async function list(args: Record<string, unknown>, root: string, l: WorkspaceLimits): Promise<ToolOutcome> {
  const { real, rel } = await confine(args.path ?? ".", root, l);
  const st = await stat(real).catch(() => undefined);
  if (st === undefined) throw finError("NOT_FOUND", `${rel || "."}: no such folder in the workspace`, { path: rel });
  if (!st.isDirectory()) throw finError("USAGE", `${rel} is not a folder`, { path: rel });
  if (l.opened !== undefined) {
    atDecided(real, l, rel);
    isDecided(await lstat(real, { bigint: true }), l, rel);
  }
  const all = await readdir(real, { withFileTypes: true });
  const entries = [];
  for (const e of all.slice(0, LIST_MAX)) {
    const kind = e.isDirectory() ? "dir" : e.isSymbolicLink() ? "link" : e.isFile() ? "file" : "other";
    entries.push({ name: e.name, kind, ...(kind === "file" ? { size: (await lstat(join(real, e.name))).size } : {}) });
  }
  return { ok: true, output: { path: rel || ".", entries, ...(all.length > LIST_MAX ? { truncated: true, total: all.length } : {}) } };
}

/**
 * Runs one workspace tool against `root` (`workspace/<sessionId>/`). Errors are thrown as
 * `FinError`s; a file system error the tools do not map is `INTERNAL` with its code and call
 * only (another error: its class name), since its message names host paths and the agent sees it.
 */
export async function workspaceTool(name: WorkspaceToolName, args: unknown, root: string, limits: WorkspaceLimits = {}): Promise<ToolOutcome> {
  const a = (args ?? {}) as Record<string, unknown>;
  if (typeof a !== "object" || Array.isArray(a)) throw finError("USAGE", `${name} takes an object`, {});
  try {
    switch (name) {
      case "workspace_read":
        return await read(a, root, limits);
      case "workspace_write":
        return await write(a, root, limits);
      case "workspace_list":
        return await list(a, root, limits);
    }
  } catch (e) {
    throw pathFree(name, e);
  }
}
