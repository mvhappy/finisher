// A project's configuration files read in the path worker (#530 re-check; `file-cache.ts`
// `prefetchFiles`): every decision reads `finisher.rules.json` and `finisher.remembered.json`, and
// a project on a mount that does not answer must cost a worker its deadline, never block the event
// loop. The read is `file-cache.ts`'s, split: the worker opens, `fstat`s and reads; the main thread
// parses and keeps (no `effect` here, `cli-overlap-core.ts`'s rule). The bytes cross only when the
// file's key (`path, ino, size, mtime, ctime`) differs from the one the main thread holds. Each
// path is `lstat`ed through the job's file system first (`path-worker-serve.ts`: traced and
// avoiding stuck places), where a dead mount blocks.
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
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

/** Reads `ask` (module docs); `racyMs`: `file-cache.ts` `RACY_MS`. */
export function readFileAsk(ask: FileAsk, env: PathEnv, racyMs: number): FileGot {
  try {
    // Through the job's file system: a dead mount blocks here, traced (module docs).
    if (env.lstat(ask.path).isSymbolicLink() && ask.regular === true) return { notRegular: true };
    if (ask.regular === true && !lstatSync(ask.path).isFile()) return { notRegular: true };
  } catch (e) {
    const code = codeOf(e);
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? "error") };
  }
  let fd: number;
  try {
    fd = openSync(ask.path, constants.O_RDONLY | NONBLOCK | (ask.regular === true ? NOFOLLOW : 0));
  } catch (e) {
    const code = codeOf(e);
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? "error") };
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile()) return ask.regular === true ? { notRegular: true } : { error: "not a regular file" };
    if (st.size > ask.max) return { error: `larger than ${ask.max} bytes` };
    const key = `${ask.path}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`;
    const readAt = Date.now();
    const racy = Math.max(st.mtimeMs, st.ctimeMs) >= readAt - racyMs;
    const mode = Number(st.mode) & 0o7777;
    if (key === ask.known && !racy) return { key, racy, mode };
    const bytes = readFileSync(fd);
    if (bytes.length > ask.max) return { error: `larger than ${ask.max} bytes` };
    return { key, racy, mode, bytes };
  } catch (e) {
    return { error: String(codeOf(e) ?? "error") };
  } finally {
    closeSync(fd);
  }
}

/**
 * A rules file written in the path worker (`remember.ts`, #530 re-check): `bytes` over `path`
 * (null: the file removed) with `mode`, atomically (a temporary file beside it, then a rename),
 * only while the file is still what the main thread read (`before`: its `sha256:` hash, null for
 * none), never through a link.
 */
export interface WriteAsk {
  readonly path: string;
  readonly bytes: Uint8Array | null;
  readonly mode: number;
  readonly before: string | null;
}

/** A write's outcome: done, refused because the file changed since it was read, or an error. */
export type Wrote = { readonly ok: true } | { readonly changed: true } | { readonly error: string };

/** Writes `w` (`WriteAsk`). */
export function writeFileAsk(w: WriteAsk, env: PathEnv): Wrote {
  let now: string | null;
  try {
    // Through the job's file system first: a dead mount blocks here, traced.
    env.lstat(w.path);
    if (!lstatSync(w.path).isFile()) return { error: "not a regular file" };
    now = `sha256:${createHash("sha256").update(readFileSync(w.path)).digest("hex")}`;
  } catch (e) {
    const code = codeOf(e);
    if (code !== "ENOENT" && code !== "ENOTDIR") return { error: String(code ?? "error") };
    now = null;
  }
  if (now !== w.before) return { changed: true };
  try {
    if (w.bytes === null) {
      rmSync(w.path, { force: true });
      return { ok: true };
    }
    const tmp = `${w.path}.${process.pid}.${randomBytes(8).toString("hex")}.tmp`;
    try {
      writeFileSync(tmp, w.bytes, { flag: "wx", mode: w.mode });
      // The mode as it was, whatever the umask.
      chmodSync(tmp, w.mode);
      renameSync(tmp, w.path);
    } catch (e) {
      rmSync(tmp, { force: true });
      throw e;
    }
    return { ok: true };
  } catch (e) {
    return { error: String(codeOf(e) ?? "error") };
  }
}
