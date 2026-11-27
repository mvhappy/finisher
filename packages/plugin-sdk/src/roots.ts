// Named handles and their roots (plugin protocol 1.0; arch D46, #312): a plugin names a file
// by `(handle, path)`, never by a host path. The host fixes every root at spawn in the
// environment (`FIN_PLUGIN_ROOT_<SCHEME>`, owner decision 2026-11-21, option B); this SDK
// reads them all once, when the plugin starts, and nothing it exports returns a joined path.
//
// The handle grammar, `rootEnvName` and the relative-path rule are `fin_plugin_api::protocol::
// handles`' twins, held to it by `crates/fin-plugin-api/tests/fixtures/handle-vectors.json`.
//
// The file API (`JobFiles`, served as `host.open`, `host.list`, `host.remove`): a handle the
// job's `PluginContext.handles` does not list is `PLUGIN_PERMISSION_DENIED {perm: fs, handle}`,
// as is a write under a read-only one; a listed handle with no root in the environment is
// `PLUGIN_PROTOCOL {reason: handleUnknown, handle}`, a root that is relative or not a
// directory `{reason: handleRoot, handle}` (both the host's bug); a path the rule refuses is
// `PLUGIN_PROTOCOL {reason: path, why, handle}`. Under `in` and `out` (a cold job's halves) a
// link at any segment under the root is refused by `open`, `list` and `remove` (`PLUGIN_PROTOCOL
// {reason: link, handle, path}`; the root itself may be a link, the host's; #447): each
// directory `lstat`ed from the root down before the call, the final file by `O_NOFOLLOW`, and
// on Linux the opened descriptor held to the root's real path and the segments
// (`/proc/self/fd`), so a parent swapped in after the walk is refused too (elsewhere, and for
// `mkdir`, `list` and `remove`, the walk alone). Only regular files open; under `pkg`, `data`
// and `tmp` the path's lexical containment is the rule and links are followed. Every open is
// non-blocking: a directory, FIFO, socket or device is `notRegular` (`PLUGIN_PROTOCOL` under `in`/`out`,
// else `PLUGIN_COMMAND_FAILED`), never waited on.
import { closeSync, constants, fstatSync, fsyncSync, ftruncateSync, lstatSync, mkdirSync, openSync, readdirSync, readSync, rmSync, statSync, writeSync } from "node:fs";
import { dirname, isAbsolute, join, sep } from "node:path";
import type { FileMode, HandleInfo, PluginFile } from "@finisher/core-types";
import { codes, PluginError, protocolError, toPluginError } from "./errors.ts";
import { type Grant, InputFile, OutputFile, openedPathMatches, realRoot, refuseLinkedParents } from "./files.ts";

/** The plugin protocol this SDK speaks (`fin_jobs::plugin_wire::PLUGIN_PROTOCOL`), sent in `hello.plugin`. */
export const PLUGIN_PROTOCOL = "1.0";
/** The envelope `v` and `minor` every plugin 1.x process sends in `hello` (frozen: `PLUGIN_WIRE_V`, `PLUGIN_WIRE_MINOR`). */
export const PLUGIN_WIRE_V = 1;
export const PLUGIN_WIRE_MINOR = 0;
/** The prefix of every root variable (`FIN_PLUGIN_ROOT_PKG`, …). */
export const ROOT_ENV = "FIN_PLUGIN_ROOT_";
/** The longest id of a `model:` or `runtime:` handle, and the longest relative path, in bytes. */
export const MAX_ID_BYTES = 128;
export const MAX_PATH_BYTES = 1024;

const BARE: ReadonlySet<string> = new Set(["pkg", "data", "tmp", "in", "out"]);
const NAMED: ReadonlySet<string> = new Set(["model", "runtime"]);
const ID = /^[a-z0-9._-]{1,128}$/;

/** `h` split into its scheme and id, or `undefined` when it is not a handle. */
function parseHandle(h: string): { readonly scheme: string; readonly id?: string } | undefined {
  const at = h.indexOf(":");
  if (at < 0) return BARE.has(h) ? { scheme: h } : undefined;
  const scheme = h.slice(0, at);
  const id = h.slice(at + 1);
  return NAMED.has(scheme) && ID.test(id) ? { scheme, id } : undefined;
}

/** Whether `h` is a handle: `pkg`, `data`, `tmp`, `in`, `out`, `model:<id>` or `runtime:<name>`, ids `[a-z0-9._-]{1,128}`. */
export const isHandle = (h: string): boolean => parseHandle(h) !== undefined;

/**
 * The spawn variable naming `handle`'s root: `FIN_PLUGIN_ROOT_<SCHEME>`, and for a `model:` or
 * `runtime:` handle `_<HEX>` after it, the upper-case hex of the id's UTF-8. `undefined` for
 * a string that is not a handle.
 */
export function rootEnvName(handle: string): string | undefined {
  const p = parseHandle(handle);
  if (p === undefined) return undefined;
  const base = `${ROOT_ENV}${p.scheme.toUpperCase()}`;
  return p.id === undefined ? base : `${base}_${Buffer.from(p.id, "utf8").toString("hex").toUpperCase()}`;
}

/** The handle a root variable names (`rootEnvName`'s inverse), or `undefined`. */
export function handleOfEnvName(name: string): string | undefined {
  if (!name.startsWith(ROOT_ENV)) return undefined;
  const rest = name.slice(ROOT_ENV.length);
  const us = rest.indexOf("_");
  const scheme = (us < 0 ? rest : rest.slice(0, us)).toLowerCase();
  const handle = us < 0 ? scheme : /^(?:[0-9A-F]{2})+$/.test(rest.slice(us + 1)) ? `${scheme}:${Buffer.from(rest.slice(us + 1), "hex").toString("utf8")}` : undefined;
  return handle !== undefined && rootEnvName(handle) === name ? handle : undefined;
}

/** Why a path is not a relative path under a handle (`fin_plugin_api` `PathError::reason`). */
export type PathRefusal = "long" | "backslash" | "colon" | "control" | "empty" | "dot";

// Unicode `Cc` (Rust's `char::is_control`).
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;

/**
 * What the relative-path rule refuses in `path`, or `undefined`: `/`-separated, at most 1024
 * UTF-8 bytes, no `\`, `:`, NUL or control character, no empty, `.` or `..` segment (never
 * absolute, never outside the root). Checked in this order, the first refusal answered. A
 * string that is not well-formed UTF-16 (a lone surrogate, which has no UTF-8) is `control`.
 */
export function pathRefusal(path: string): PathRefusal | undefined {
  if (!path.isWellFormed()) return "control";
  if (Buffer.byteLength(path, "utf8") > MAX_PATH_BYTES) return "long";
  for (const c of path) {
    if (c === "\\") return "backslash";
    if (c === ":") return "colon";
    if (CONTROL.test(c)) return "control";
  }
  for (const s of path.split("/")) {
    if (s === "") return "empty";
    if (s === "." || s === "..") return "dot";
  }
  return undefined;
}

/** Every root variable in `env` by its handle (read once, at the plugin's start; not unset). */
export function readRoots(env: Readonly<Record<string, string | undefined>>): ReadonlyMap<string, string> {
  const roots = new Map<string, string>();
  for (const [name, value] of Object.entries(env)) {
    const handle = handleOfEnvName(name);
    if (handle !== undefined && value !== undefined) roots.set(handle, value);
  }
  return roots;
}

/** One entry of `list`: its name and what it is (a link is not followed). */
export interface DirEntry {
  readonly name: string;
  readonly kind: "file" | "dir" | "link" | "other";
}

/** `in` and `out` are a cold job's halves: links refused, regular files only. */
const strict = (handle: string): boolean => handle === "in" || handle === "out";
/** `O_NOFOLLOW` where the OS has it; Windows has none (an `lstat` check stands in there). */
const NOFOLLOW: number = constants.O_NOFOLLOW ?? 0;
/**
 * `O_NONBLOCK` where the OS has it (Windows has no FIFOs): an open never waits on a FIFO's
 * peer; the descriptor is then held to a regular file (`fin-shm`'s `open/unix.rs`). Node
 * cannot clear the flag (no `fcntl`), and it is without effect on a regular file's reads and
 * writes, so the descriptor is kept: a reopen could meet a file swapped in between.
 */
const NONBLOCK: number = constants.O_NONBLOCK ?? 0;
/** `O_DSYNC` where the OS has it (not Windows): each write is on the disk when it returns, no `fsync` needed. */
const DSYNC: number | undefined = constants.O_DSYNC;

type Where = { readonly handle: string; readonly path: string };

/** A failure of `fs` under a handle: Node's permission model, a link (`ELOOP`) or I/O; the details never hold the root. */
function fsError(e: unknown, w: Where, doing: string): PluginError {
  if (e instanceof PluginError) return e;
  const code = typeof e === "object" && e !== null ? (e as { code?: unknown }).code : undefined;
  if (code === "ERR_ACCESS_DENIED") return toPluginError(e);
  if (code === "ELOOP" || code === "EMLINK") return protocolError(`${w.handle}:${w.path} is a link`, { reason: "link", ...w });
  const details: { [k: string]: unknown } = { reason: "io", ...w };
  if (typeof code === "string") details["nodeCode"] = code;
  return new PluginError(codes.PLUGIN_COMMAND_FAILED, `${w.handle}:${w.path} could not be ${doing}${typeof code === "string" ? ` (${code})` : ""}`, details);
}

const linkError = (w: Where): PluginError => protocolError(`${w.handle}:${w.path} is a link`, { reason: "link", ...w });

/** A file opened by handle: read and written by position. Its path is not exposed. */
export class HandleFile {
  readonly handle: string;
  readonly path: string;
  readonly mode: FileMode;
  #fd: number | undefined;
  readonly #durable: boolean;

  /** @internal Opened by `host.open`. */
  constructor(w: Where, mode: FileMode, fd: number, durable = false) {
    this.handle = w.handle;
    this.path = w.path;
    this.mode = mode;
    this.#fd = fd;
    this.#durable = durable;
  }

  /** Its size now. */
  size(): number {
    try {
      return fstatSync(this.#open()).size;
    } catch (e) {
      throw fsError(e, this, "read");
    }
  }

  /** Up to `length` bytes at `offset` (fewer at the end of the file). */
  read(offset: number, length: number): Uint8Array {
    const fd = this.#open();
    if (this.mode === "write") throw new PluginError(codes.PLUGIN_PERMISSION_DENIED, `${this.handle}:${this.path} is open for writing only`, { perm: "fs", handle: this.handle, access: "read" });
    if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(length) || offset < 0 || length < 0) throw new RangeError("offset and length are non-negative integers");
    const buf = new Uint8Array(length);
    let done = 0;
    try {
      while (done < length) {
        const got = readSync(fd, buf, done, length - done, offset + done);
        if (got === 0) break;
        done += got;
      }
    } catch (e) {
      throw fsError(e, this, "read");
    }
    return buf.subarray(0, done);
  }

  /** All of it. */
  readAll(): Uint8Array {
    return this.read(0, this.size());
  }

  /** Writes all of `bytes` at `offset` (the file grows as needed). */
  write(offset: number, bytes: Uint8Array): void {
    const fd = this.#open();
    if (this.mode === "read") throw new PluginError(codes.PLUGIN_PERMISSION_DENIED, `${this.handle}:${this.path} is open for reading only`, { perm: "fs", handle: this.handle, access: "readWrite" });
    if (!Number.isSafeInteger(offset) || offset < 0) throw new RangeError("offset is a non-negative integer");
    let done = 0;
    try {
      while (done < bytes.length) done += writeSync(fd, bytes, done, bytes.length - done, offset + done);
    } catch (e) {
      throw fsError(e, this, "written");
    }
  }

  /**
   * Flushes what was written to the disk where the open did not (`durable` opens with `O_DSYNC`
   * where the OS has it). Node's permission model refuses `fsync` (Node 24), so there a sync it
   * refuses is left to the host, which syncs its own copy.
   */
  sync(): void {
    if (this.#durable) return;
    try {
      fsyncSync(this.#open());
    } catch (e) {
      if ((e as { code?: unknown }).code === "ERR_ACCESS_DENIED") return;
      throw fsError(e, this, "written");
    }
  }

  close(): void {
    if (this.#fd !== undefined) closeSync(this.#fd);
    this.#fd = undefined;
  }

  #open(): number {
    if (this.#fd === undefined) throw new Error(`${this.handle}:${this.path} is closed`);
    return this.#fd;
  }
}

/**
 * One job's files by handle: the process's roots, the job's `handles` and its `start.files`.
 * The joined paths stay inside (no method returns one).
 */
export class JobFiles {
  readonly #roots: ReadonlyMap<string, string>;
  readonly #handles: { readonly [h: string]: HandleInfo };
  readonly #files: ReadonlyArray<PluginFile>;
  /** Each strict handle's real root, taken once (the Linux post-open check). */
  readonly #real = new Map<string, string | undefined>();

  constructor(roots: ReadonlyMap<string, string>, handles: { readonly [h: string]: HandleInfo } | undefined, files: ReadonlyArray<PluginFile> | undefined) {
    this.#roots = roots;
    this.#handles = handles ?? {};
    this.#files = files ?? [];
  }

  /** The job's files (a cold job's `in`/`out`), by name and handle. */
  get files(): ReadonlyArray<PluginFile> {
    return this.#files;
  }

  /**
   * `path` under `handle` joined to its root, for `access`: `""` names the root itself (a
   * file handle's file, a directory handle's listing).
   */
  #resolve(handle: string, path: string, access: "read" | "readWrite", root: "file" | "dir" | "entry"): string {
    const info = Object.hasOwn(this.#handles, handle) ? this.#handles[handle] : undefined;
    if (info === undefined) throw new PluginError(codes.PLUGIN_PERMISSION_DENIED, `the job may not use the handle ${JSON.stringify(handle)}`, { perm: "fs", handle });
    if (access === "readWrite" && info.access !== "readWrite") throw new PluginError(codes.PLUGIN_PERMISSION_DENIED, `the handle ${handle} is read-only for this job`, { perm: "fs", handle, access: "readWrite" });
    const base = this.#roots.get(handle);
    if (base === undefined) throw protocolError(`the handle ${handle} has no root in this process`, { reason: "handleUnknown", handle });
    if (!isAbsolute(base)) throw protocolError(`the handle ${handle}'s root is not absolute`, { reason: "handleRoot", handle });
    const asRoot = path === "" && (info.kind === "file" ? root === "file" : root === "dir");
    if (!asRoot) {
      const why = info.kind === "file" ? "fileHandle" : pathRefusal(path);
      if (why !== undefined) throw protocolError(`${JSON.stringify(path)} is not a path under ${handle}`, { reason: "path", why, handle });
    }
    let st;
    try {
      st = statSync(base);
    } catch {
      throw protocolError(`the handle ${handle}'s root does not exist`, { reason: "handleRoot", handle });
    }
    if (st.isDirectory() !== (info.kind === "dir")) throw protocolError(`the handle ${handle}'s root is not a ${info.kind === "dir" ? "directory" : "file"}`, { reason: "handleRoot", handle });
    if (asRoot) return base;
    const full = join(base, ...path.split("/"));
    // Lexical containment: the rule's segments cannot leave the root; checked all the same.
    if (!full.startsWith(base.endsWith(sep) ? base : base + sep)) throw protocolError(`${JSON.stringify(path)} leaves ${handle}`, { reason: "path", why: "dot", handle });
    return full;
  }

  /** `handle`'s real root, taken once per job; `undefined` when it cannot be read. */
  #realRoot(handle: string): string | undefined {
    if (!this.#real.has(handle)) this.#real.set(handle, realRoot(this.#roots.get(handle) ?? ""));
    return this.#real.get(handle);
  }

  /**
   * Under `in` and `out`, refuses a link at any directory of `path` below the root (with
   * `last`, the final segment too; #447); a missing one ends the walk when `missingOk`.
   */
  #noLinkedParents(w: Where, last: boolean, missingOk = false): void {
    if (!strict(w.handle) || w.path === "") return;
    try {
      refuseLinkedParents(this.#roots.get(w.handle) ?? "", w.path, () => linkError(w), last);
    } catch (e) {
      if (!(missingOk && (e as { code?: unknown }).code === "ENOENT")) throw e;
    }
  }

  /** Refuses a final link where the OS has no `O_NOFOLLOW` (a check before the open). */
  #noLink(full: string, w: Where): void {
    if (!strict(w.handle) || constants.O_NOFOLLOW !== undefined) return;
    let link = false;
    try {
      link = lstatSync(full).isSymbolicLink();
    } catch {
      return;
    }
    if (link) throw linkError(w);
  }

  /**
   * Opens `path` under `handle`: `read`; `write` creates or truncates it, parent directories
   * made; `readWrite` opens it for both, created (with its parents) when missing. `durable`
   * (a write): with `O_DSYNC` where the OS has it (`HandleFile.sync`).
   */
  open(handle: string, path: string, mode: FileMode = "read", durable = false): HandleFile {
    if (mode !== "read" && mode !== "write" && mode !== "readWrite") throw new RangeError("mode is read, write or readWrite");
    const w = { handle, path };
    const full = this.#resolve(handle, path, mode === "read" ? "read" : "readWrite", "file");
    this.#noLink(full, w);
    // `write` truncates only once the checks pass (never a file the post-open check refuses).
    const dsync = durable && mode !== "read" && DSYNC !== undefined;
    const flags = (mode === "read" ? constants.O_RDONLY : (mode === "write" ? constants.O_WRONLY : constants.O_RDWR) | constants.O_CREAT) | (dsync ? DSYNC : 0);
    const notRegular = (): PluginError => new PluginError(strict(handle) ? codes.PLUGIN_PROTOCOL : codes.PLUGIN_COMMAND_FAILED, `${handle}:${path} is not a regular file`, { reason: "notRegular", ...w });
    let fd: number;
    try {
      // Walked before the parents are made (`mkdir` follows a link) and again after.
      this.#noLinkedParents(w, false, mode !== "read");
      if (mode !== "read" && full !== this.#roots.get(handle)) {
        mkdirSync(dirname(full), { recursive: true });
        this.#noLinkedParents(w, false);
      }
      fd = openSync(full, flags | NONBLOCK | (strict(handle) ? NOFOLLOW : 0), 0o600);
    } catch (e) {
      // A FIFO with no reader opened for writing, a socket, a device with no driver; a
      // directory opened with `O_CREAT` (`write`, `readWrite`; libuv says `EISDIR` on Windows too).
      const code = (e as { code?: unknown }).code;
      if (code === "ENXIO" || code === "EISDIR") throw notRegular();
      throw fsError(e, w, mode === "read" ? "read" : "written");
    }
    try {
      // Linux: what was opened is the path under the root's real path (`/proc/self/fd`).
      const real = strict(handle) && path !== "" ? this.#realRoot(handle) : undefined;
      if (real !== undefined && openedPathMatches(fd, join(real, ...path.split("/"))) === false) throw linkError(w);
      if (!fstatSync(fd).isFile()) throw notRegular();
      if (mode === "write") ftruncateSync(fd, 0);
    } catch (e) {
      closeSync(fd);
      throw fsError(e, w, mode === "read" ? "read" : "written");
    }
    return new HandleFile(w, mode, fd, dsync);
  }

  /** The entries of the directory `path` under `handle` (`""`: its root), sorted by name. */
  list(handle: string, path = ""): DirEntry[] {
    const w = { handle, path };
    const full = this.#resolve(handle, path, "read", "dir");
    try {
      this.#noLinkedParents(w, true);
      return readdirSync(full, { withFileTypes: true })
        .map((d): DirEntry => ({ name: d.name, kind: d.isSymbolicLink() ? "link" : d.isFile() ? "file" : d.isDirectory() ? "dir" : "other" }))
        .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    } catch (e) {
      throw fsError(e, w, "listed");
    }
  }

  /** Removes `path` under `handle`: a file, a link (not what it points to) or a directory with all it holds. */
  remove(handle: string, path: string): void {
    const w = { handle, path };
    const full = this.#resolve(handle, path, "readWrite", "entry");
    try {
      this.#noLinkedParents(w, false);
      rmSync(full, { recursive: true });
    } catch (e) {
      throw fsError(e, w, "removed");
    }
  }

  /** The job file `name` (`start.files`) as an input or an output of its declared size. */
  jobFile(name: string, as: "input"): InputFile;
  jobFile(name: string, as: "output"): OutputFile;
  jobFile(name: string, as: "input" | "output"): InputFile | OutputFile {
    const f = this.#files.find((g) => g.name === name);
    if (f === undefined) throw protocolError(`the job has no file ${JSON.stringify(name)}`, { reason: "noFile", file: name });
    const path = this.#resolve(f.handle, f.path, as === "input" ? "read" : "readWrite", "file");
    const root = this.#roots.get(f.handle);
    const real = strict(f.handle) ? this.#realRoot(f.handle) : undefined;
    const under = root === undefined || path === root ? {} : { under: { root, path: f.path, ...(real === undefined ? {} : { real }) } };
    const grant: Grant = { name, path, mode: f.mode, ...under, ...(f.bytes === undefined ? {} : { bytes: f.bytes }) };
    return as === "input" ? new InputFile(grant) : new OutputFile(grant);
  }
}
