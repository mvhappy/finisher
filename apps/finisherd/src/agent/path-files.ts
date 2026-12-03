// A project's configuration files read in the path worker (#530 re-check; `file-cache.ts`
// `prefetchFiles`): every decision reads `finisher.rules.json` and `finisher.remembered.json`, and
// a project on a mount that does not answer must cost a worker its deadline, never block the event
// loop. The read is `file-cache.ts`'s, split: the worker opens, `fstat`s and reads; the main thread
// parses and keeps (no `effect` here, `cli-overlap-core.ts`'s rule). The bytes cross only when the
// file's key (`path, ino, size, mtime, ctime`) differs from the one the main thread holds. Each
// call on a path runs through the job's file system (`PathEnv.around`, `path-worker-serve.ts`:
// traced and avoiding stuck places), so a dead mount that answers `lstat` from cached attributes
// but blocks in `open` or a read still names its place.
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, closeSync, constants, fstatSync, lstatSync, openSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import type { PathEnv } from "./cli-kernel.ts";

/** One file to read: its path, the key the main thread holds (none: read it), whether it must be a regular file itself (no link), its cap. */
export interface FileAsk {
  readonly path: string;
  readonly known?: string;
  readonly regular?: true;
  readonly max: number;
}

/** What a read found: nothing there, an error, not a regular file, or the file's key, whether it changed too recently to keep (`RACY_MS`), and its bytes unless the key is the one held. */
export type FileGot = { readonly absent: true } | { readonly error: string } | { readonly notRegular: true } | { readonly key: string; readonly racy: boolean; readonly mode: number; readonly bytes?: Uint8Array };

/** Not following a FIFO into a blocking open (0 where the platform has no such flag). */
const NONBLOCK = constants.O_NONBLOCK ?? 0;
const NOFOLLOW = constants.O_NOFOLLOW ?? 0;

const codeOf = (e: unknown): unknown => (e as { code?: unknown } | null)?.code;

/** `f` on `p` through `env` (`PathEnv.around`): traced, and refused at once under a stuck place (#530 re-check). */
const at = <T>(env: PathEnv, p: string, f: () => T): T => (env.around === undefined ? f() : env.around(p, f));

/** Reads `ask` (module docs); `racyMs`: `file-cache.ts` `RACY_MS`. */
export function readFileAsk(ask: FileAsk, env: PathEnv, racyMs: number): FileGot {
  const { path } = ask;
  try {
    // Every call on the path through the job's file system: a dead mount blocks in any of them, traced.
    if (ask.regular === true && !at(env, path, () => lstatSync(path)).isFile()) return { notRegular: true };
  } catch (e) {
    const code = codeOf(e);
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? "error") };
  }
  let fd: number;
  try {
    fd = at(env, path, () => openSync(path, constants.O_RDONLY | NONBLOCK | (ask.regular === true ? NOFOLLOW : 0)));
  } catch (e) {
    const code = codeOf(e);
    if (code === "ELOOP" && ask.regular === true) return { notRegular: true };
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? "error") };
  }
  try {
    const st = at(env, path, () => fstatSync(fd));
    if (!st.isFile()) return ask.regular === true ? { notRegular: true } : { error: "not a regular file" };
    if (st.size > ask.max) return { error: `larger than ${ask.max} bytes` };
    const key = `${path}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`;
    const readAt = Date.now();
    const racy = Math.max(st.mtimeMs, st.ctimeMs) >= readAt - racyMs;
    const mode = Number(st.mode) & 0o7777;
    if (key === ask.known && !racy) return { key, racy, mode };
    const bytes = at(env, path, () => readFileSync(fd));
    if (bytes.length > ask.max) return { error: `larger than ${ask.max} bytes` };
    return { key, racy, mode, bytes };
  } catch (e) {
    return { error: String(codeOf(e) ?? "error") };
  } finally {
    // Closing can wait on the server too (an NFSv4 CLOSE): traced like every other call.
    at(env, path, () => closeSync(fd));
  }
}

/**
 * A rules file written in the path worker (`remember.ts`, #530 re-check): `bytes` over `path`
 * (null: the file removed) with `mode`, atomically (a temporary file beside it, then a rename),
 * only while the file is still what the main thread read (`before`: its `sha256:` hash, null for
 * none), never through a link: the comparison reads the file through one descriptor opened
 * `O_NOFOLLOW` (`fstat` and read on it), so a link swapped in after the `lstat` is refused, never
 * compared by its target's bytes (8I Task 10 review).
 */
export interface WriteAsk {
  readonly path: string;
  readonly bytes: Uint8Array | null;
  readonly mode: number;
  readonly before: string | null;
  /**
   * The folder must still be this project's (8I Task 10, `customise.set`): `path`'s
   * `finisher.project.json` beside it must name `id`, read without following a link, in this job
   * right before the comparison and again right before the rename (`anotherProject` otherwise).
   */
  readonly project?: { readonly file: string; readonly id: string; readonly max: number };
}

/** A write's outcome: done, refused because the file changed since it was read (or its folder holds another project), or an error. */
export type Wrote = { readonly ok: true } | { readonly changed: true } | { readonly anotherProject: true } | { readonly error: string };

/** A file's identity through one `O_NOFOLLOW` descriptor: its device, inode and `sha256:` hash; `null` when nothing is there. */
interface Seen {
  readonly dev: number;
  readonly ino: number;
  readonly hash: string;
}

/** `path` as it is now (`Seen`), `null` when absent, or `"notRegular"` for a link or anything not a regular file, through `env` (`at`). */
function seenAt(path: string, env: PathEnv): Seen | null | "notRegular" {
  return at(env, path, () => {
    let fd: number;
    try {
      fd = openSync(path, constants.O_RDONLY | NONBLOCK | NOFOLLOW);
    } catch (e) {
      const code = codeOf(e);
      if (code === "ENOENT" || code === "ENOTDIR") return null;
      if (code === "ELOOP") return "notRegular";
      throw e;
    }
    try {
      const st = fstatSync(fd);
      if (!st.isFile()) return "notRegular";
      return { dev: Number(st.dev), ino: Number(st.ino), hash: `sha256:${createHash("sha256").update(readFileSync(fd)).digest("hex")}` };
    } finally {
      closeSync(fd);
    }
  });
}

const sameSeen = (a: Seen | null, b: Seen | null): boolean => (a === null || b === null ? a === b : a.dev === b.dev && a.ino === b.ino && a.hash === b.hash);

/** Whether `file` (an `O_NOFOLLOW` read, at most `max` bytes) names project `id`; an unreadable or other file does not. */
function namesProject(project: NonNullable<WriteAsk["project"]>, env: PathEnv): boolean {
  return at(env, project.file, () => {
    let fd: number;
    try {
      fd = openSync(project.file, constants.O_RDONLY | NONBLOCK | NOFOLLOW);
    } catch {
      return false;
    }
    try {
      const st = fstatSync(fd);
      if (!st.isFile() || st.size > project.max) return false;
      return (JSON.parse(readFileSync(fd).toString("utf8")) as { id?: unknown } | null)?.id === project.id;
    } catch {
      return false;
    } finally {
      closeSync(fd);
    }
  });
}

/**
 * Writes `w` (`WriteAsk`). The file is compared with what the main thread read (its hash), then
 * checked again, through a fresh `O_NOFOLLOW` descriptor (device, inode, hash), immediately before
 * the rename or the removal (8I Task 10 re-review): a save made meanwhile answers `changed` and is
 * kept; a check that fails to read (`EACCES`, an I/O error) answers that error, never `changed`.
 * With `project`, the folder's `finisher.project.json` is read just before each of the two checks.
 *
 * **What stays open** (no file system offers a compare-and-swap on a path): the last check opens
 * the file, reads, hashes and closes it, then the rename runs; an edit (an editor's atomic save
 * included) that lands anywhere from that final `open` to the `rename` is replaced, and a folder
 * swapped after the last project check is written into. `remember` has always had that window.
 * The same holds for the folders above the file: a `customise.set` path is the canonical folder
 * captured and checked at resolution, so a link on the way retargeted later changes nothing; a
 * parent folder renamed or swapped for another between the last check and the rename is that
 * same window, and is not closed either.
 */
export function writeFileAsk(w: WriteAsk, env: PathEnv): Wrote {
  const { path } = w;
  let first: Seen | null;
  try {
    // Every call on the path through the job's file system (`at`): traced, a dead mount blocks there.
    if (!at(env, path, () => lstatSync(path)).isFile()) return { error: "not a regular file" };
    const got = seenAt(path, env);
    if (got === "notRegular") return { error: "not a regular file" };
    first = got;
  } catch (e) {
    const code = codeOf(e);
    if (code === "ELOOP") return { error: "not a regular file" };
    if (code !== "ENOENT" && code !== "ENOTDIR") return { error: String(code ?? "error") };
    first = null;
  }
  if (w.project !== undefined && !namesProject(w.project, env)) return { anotherProject: true };
  if ((first?.hash ?? null) !== w.before) return { changed: true };
  /** The file is still the one compared (`undefined`), or what to answer instead. */
  const recheck = (): Wrote | undefined => {
    if (w.project !== undefined && !namesProject(w.project, env)) return { anotherProject: true };
    let now: Seen | null | "notRegular";
    try {
      now = seenAt(path, env);
    } catch (e) {
      return { error: String(codeOf(e) ?? "error") };
    }
    // A link or another kind of file in its place changed it; a read that failed is that error.
    if (now === "notRegular") return { changed: true };
    return sameSeen(now, first) ? undefined : { changed: true };
  };
  try {
    sweepTemps(path, env);
    if (w.bytes === null) {
      const refused = recheck();
      if (refused !== undefined) return refused;
      at(env, path, () => rmSync(path, { force: true }));
      return { ok: true };
    }
    const bytes = w.bytes;
    const tmp = `${path}.${process.pid}.${randomBytes(8).toString("hex")}${TMP_SUFFIX}`;
    try {
      at(env, path, () => {
        writeFileSync(tmp, bytes, { flag: "wx", mode: w.mode });
        // The mode as it was, whatever the umask.
        chmodSync(tmp, w.mode);
      });
      const refused = recheck();
      if (refused !== undefined) {
        at(env, path, () => rmSync(tmp, { force: true }));
        return refused;
      }
      at(env, path, () => renameSync(tmp, path));
    } catch (e) {
      at(env, path, () => rmSync(tmp, { force: true }));
      throw e;
    }
    return { ok: true };
  } catch (e) {
    return { error: String(codeOf(e) ?? "error") };
  }
}

const TMP_SUFFIX = ".tmp";
/**
 * How old a temporary file of a write must be to be swept as left by a write that never finished
 * (ms): its mtime is the server's clock, compared with this host's, so the margin is wide.
 */
const TMP_STALE_MS = 10 * 60_000;

/** Removes the temporaries of earlier writes to `path` left in its folder by a write that never finished (a terminated thread). */
function sweepTemps(path: string, env: PathEnv): void {
  const dir = env.path.dirname(path);
  const prefix = `${env.path.basename(path)}.`;
  const stale = Date.now() - TMP_STALE_MS;
  try {
    at(env, dir, () => {
      for (const name of readdirSync(dir)) {
        if (!name.startsWith(prefix) || !name.endsWith(TMP_SUFFIX) || !/^\d+\.[0-9a-f]{16}$/.test(name.slice(prefix.length, -TMP_SUFFIX.length))) continue;
        const p = env.path.join(dir, name);
        if (lstatSync(p).mtimeMs < stale) rmSync(p, { force: true });
      }
    });
  } catch {
    // Best effort: a write is never refused for a temporary it could not sweep.
  }
}
