// Configuration files read at every decision (7B's rule files, 7F's hook files): each is
// opened and `fstat`ed, and what was parsed from it is kept by `(path, ino, size, mtime,
// ctime)`; any change re-reads it, hashing and parsing the one buffer read (what is hashed is
// what applies). A file changed within `RACY_MS` of being read is not kept (a second change in
// the same timestamp tick could keep its key). A FIFO is never opened blocking; anything but a
// regular file, or one larger than `CONFIG_FILE_MAX`, is an error.
//
// **Off the event loop** (#530 re-check): a decision's project files (`rule-layers.ts`) are read
// first in the path worker (`prefetchFiles`, `path-files.ts`), bounded, and the synchronous
// readers then take them from that snapshot (`withSnapshot`), never from the disk; a snapshot
// that did not answer in time holds every file as `late` (an error: the caller fails closed).
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync } from "node:fs";
import type { FileGot } from "./path-files.ts";
import { LATE } from "./path-job.ts";
import { pathWorker, type PathWorker } from "./path-worker.ts";

/** The largest configuration file read; a larger one is unreadable. */
export const CONFIG_FILE_MAX = 256 * 1024;
/** A file changed this recently (ms) is read again at every decision (see the module docs). */
export const RACY_MS = 2000;
/** Files whose parsed value is kept at most (past it the cache starts again). */
const CACHE_MAX = 1024;

/** A file's bytes as trust records them (`sha256:<hex>`). */
export const hashOf = (bytes: Buffer) => `sha256:${createHash("sha256").update(bytes).digest("hex")}`;

/** A file's state: absent, unreadable, or read (its hash, and its value or why it does not parse). */
export type Read<T> = { readonly absent: true } | { readonly error: string } | { readonly hash: string; readonly value?: T; readonly invalid?: string };

const cache = new Map<string, { readonly key: string; readonly read: Read<unknown> }>();
/** Not following a FIFO into a blocking open (Windows has no such flag: 0). */
const NONBLOCK = constants.O_NONBLOCK ?? 0;

/** The first line of an error's message, whitespace collapsed. */
export const firstLine = (e: unknown) => (e instanceof Error ? e.message : String(e)).replace(/\s+/g, " ").trim();

/**
 * `path` read and parsed with `parse` (its JSON in, the value out; a throw is `invalid`), kept
 * per `slot`: a slot is one reader's view of one file, so two readers of the same file (the
 * rules and the hooks of `settings.json`) never share a parsed value.
 */
export function readCached<T>(path: string, slot: string, parse: (json: unknown) => T): Read<T> {
  return readCachedBytes(path, slot, (bytes) => parse(JSON.parse(bytes.toString("utf8")) as unknown));
}

/** As `readCached`, for any file (`parse` takes its bytes), at most `max` bytes. */
export function readCachedBytes<T>(path: string, slot: string, parse: (bytes: Buffer) => T, max = CONFIG_FILE_MAX): Read<T> {
  const got = current?.files.get(path);
  if (got !== undefined) return fromSnapshot(got, slot, parse, current?.held?.get(path));
  let fd: number;
  try {
    fd = openSync(path, constants.O_RDONLY | NONBLOCK);
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? e) };
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile()) return { error: "not a regular file" };
    if (st.size > max) return { error: `larger than ${max} bytes` };
    const key = `${path}\0${st.ino}\0${st.size}\0${st.mtimeMs}\0${st.ctimeMs}`;
    const hit = cache.get(slot);
    if (hit?.key === key) return hit.read as Read<T>;
    const readAt = Date.now();
    const bytes = readFileSync(fd);
    if (bytes.length > max) return { error: `larger than ${max} bytes` };
    const hash = hashOf(bytes);
    let read: Read<T>;
    try {
      read = { hash, value: parse(bytes) };
    } catch (e) {
      read = { hash, invalid: firstLine(e) };
    }
    if (Math.max(st.mtimeMs, st.ctimeMs) < readAt - RACY_MS) {
      if (cache.size >= CACHE_MAX) cache.clear();
      cache.set(slot, { key, read });
    } else {
      cache.delete(slot);
    }
    return read;
  } catch (e) {
    return { error: String((e as { code?: unknown }).code ?? e) };
  } finally {
    closeSync(fd);
  }
}

/**
 * `path`'s bytes read once, with no cache (what a person binds, such as a trust's remembered
 * file, #687 P2): never through a link (`O_NOFOLLOW`) or into a blocking FIFO, a regular file of
 * at most `max` bytes, else an error. Where there is no `O_NOFOLLOW` (Windows), `open` follows a
 * link, so the name is looked at without following before the open (a link is never opened) and
 * after it (`media/no-follow.ts`, #861): unless it is still the very file the handle holds, a
 * regular file and no link, nothing is read (a swap or an unlink in between is an error).
 */
export function readBytesOnce(path: string, max = CONFIG_FILE_MAX): { readonly absent: true } | { readonly error: string } | { readonly bytes: Buffer } {
  const noFollow = constants.O_NOFOLLOW;
  if (noFollow === undefined) {
    try {
      if (!lstatSync(path, { bigint: true }).isFile()) return { error: "not a regular file" };
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? e) };
    }
  }
  let fd: number;
  try {
    fd = openSync(path, constants.O_RDONLY | NONBLOCK | (noFollow ?? 0));
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? { absent: true } : { error: String(code ?? e) };
  }
  try {
    if (noFollow === undefined) {
      const held = fstatSync(fd, { bigint: true });
      if (!held.isFile()) return { error: "not a regular file" };
      // Thrown when the name is gone since the open: caught below, an error (fail closed).
      const named = lstatSync(path, { bigint: true });
      if (named.isSymbolicLink() || !named.isFile() || named.dev !== held.dev || named.ino !== held.ino) return { error: "not a regular file" };
      if (held.size > max) return { error: `larger than ${max} bytes` };
      const bytes = readFileSync(fd);
      return bytes.length > max ? { error: `larger than ${max} bytes` } : { bytes };
    }
    const st = fstatSync(fd);
    if (!st.isFile()) return { error: "not a regular file" };
    if (st.size > max) return { error: `larger than ${max} bytes` };
    const bytes = readFileSync(fd);
    return bytes.length > max ? { error: `larger than ${max} bytes` } : { bytes };
  } catch (e) {
    return { error: String((e as { code?: unknown }).code ?? e) };
  } finally {
    closeSync(fd);
  }
}

/** One file a snapshot reads (`prefetchFiles`): its path, its cache slot, whether it must be a regular file itself (no link), its cap (default `CONFIG_FILE_MAX`). */
export interface FileWanted {
  readonly path: string;
  readonly slot: string;
  readonly regular?: true;
  readonly max?: number;
}

/**
 * A decision's files read off the event loop (module docs); `late`: they did not answer in time,
 * the read failed, or a file the worker found unchanged has no read kept for it (fail closed).
 * `held`: each slot's kept read as it was when its key was sent, so a cache cleared or replaced
 * before the layers run never loses it (#530 re-check). `takenAt`: when it was asked (monotonic
 * ms), so a remembered record written since is never judged by it (`trust.ts` `pruneRemembered`).
 */
export interface FileSnapshot {
  readonly files: ReadonlyMap<string, FileGot>;
  readonly late: boolean;
  readonly held?: ReadonlyMap<string, { readonly key: string; readonly read: Read<unknown> }>;
  readonly takenAt?: number;
}

/** How long a decision waits for its files (ms): the path worker's run bound for a guard check. */
export const FILES_DEADLINE_MS = 1000;

/** `wanted` read in the path worker (module docs), sending the key each slot holds so unchanged bytes never cross. */
export async function prefetchFiles(wanted: readonly FileWanted[], worker: PathWorker = pathWorker(), runMs = FILES_DEADLINE_MS): Promise<FileSnapshot> {
  const takenAt = performance.now();
  if (wanted.length === 0) return { files: new Map(), late: false, takenAt };
  // Each slot's kept read, captured with the key sent: what an unchanged answer stands for.
  const held = new Map<string, { readonly key: string; readonly read: Read<unknown> }>();
  for (const w of wanted) {
    const hit = cache.get(w.slot);
    if (hit !== undefined) held.set(w.path, hit);
  }
  const asks = wanted.map((w) => ({ path: w.path, max: w.max ?? CONFIG_FILE_MAX, ...(w.regular === true ? { regular: true as const } : {}), ...(held.has(w.path) ? { known: held.get(w.path)!.key } : {}) }));
  const job = { workspace: "", platform: process.platform, files: { asks, racyMs: RACY_MS } };
  const answer = await worker.run(job, process.platform, undefined, runMs);
  const got = answer === LATE ? undefined : answer.files;
  if (got === undefined || got.length !== wanted.length) return { files: new Map(wanted.map((w) => [w.path, { error: "late" }])), late: true, takenAt };
  const files = new Map(wanted.map((w, i) => [w.path, got[i]!]));
  // An unchanged answer with no read held for that very key cannot be judged: fail closed.
  const unjudged = [...files].some(([path, g]) => "key" in g && g.bytes === undefined && held.get(path)?.key !== g.key);
  return { files, late: unjudged, held, takenAt };
}

/** The snapshot the synchronous readers take files from now (`withSnapshot`). */
let current: FileSnapshot | undefined;

/** Runs `f` with `snapshot`'s files in place of the disk's (module docs); none: as ever. */
export function withSnapshot<T>(snapshot: FileSnapshot | undefined, f: () => T): T {
  const before = current;
  current = snapshot;
  try {
    return f();
  } finally {
    current = before;
  }
}

/** What `path` is, without following a link: from the snapshot when it holds it (a link or anything else: `other`), else `lstat` now. */
export function entryKind(path: string): "file" | "absent" | "other" {
  const got = current?.files.get(path);
  if (got !== undefined) return "absent" in got ? "absent" : "key" in got ? "file" : "other";
  try {
    return lstatSync(path).isFile() ? "file" : "other";
  } catch (e) {
    const code = (e as { code?: unknown }).code;
    return code === "ENOENT" || code === "ENOTDIR" ? "absent" : "other";
  }
}

/** `readCachedBytes` on a snapshot's read (module docs): kept as a read from the disk is. */
function fromSnapshot<T>(got: FileGot, slot: string, parse: (bytes: Buffer) => T, held: { readonly key: string; readonly read: Read<unknown> } | undefined): Read<T> {
  if ("absent" in got) return { absent: true };
  if ("error" in got) return { error: got.error };
  if ("notRegular" in got) return { error: "not a regular file" };
  // Unchanged: the read held when its key was sent, whatever the cache holds now (#530 re-check).
  if (got.bytes === undefined) return held?.key === got.key ? (held.read as Read<T>) : { error: "late" };
  const bytes = Buffer.from(got.bytes.buffer, got.bytes.byteOffset, got.bytes.byteLength);
  let read: Read<T>;
  try {
    read = { hash: hashOf(bytes), value: parse(bytes) };
  } catch (e) {
    read = { hash: hashOf(bytes), invalid: firstLine(e) };
  }
  if (!got.racy) {
    if (cache.size >= CACHE_MAX) cache.clear();
    cache.set(slot, { key: got.key, read });
  } else {
    cache.delete(slot);
  }
  return read;
}
