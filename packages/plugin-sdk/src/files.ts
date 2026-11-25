// A cold kind's job files (8C onward; plan 8B Decision 5, spec §3.5): 5C maps `in/` and `out/`
// files of the job directory into `start.files`, which reach a plugin by handle (`in`, `out`)
// and a path relative to its root (plugin protocol 1.0, `host.input(name)` and
// `host.output(name)`; `roots.ts` joins the path, never exported). A Node plugin reads inputs only by position
// (`fs.readSync` at an offset: no mapping, no rings) and writes outputs only inside the size
// 5C created them at, never growing or truncating them; the host validates a copy of what it
// reads back. Files are opened as `fin-shm` opens them, as far as Node can: no link at any
// segment under the handle's root (each directory `lstat`ed from the root down, the final
// one refused by `O_NOFOLLOW` where the OS has it), non-blocking (a FIFO is never waited on),
// a regular file of its declared size, and an input with one link only (a hard link is
// `link`). The segment checks run before the open; on Linux the opened descriptor is then
// held to the root's real path and the segments (`/proc/self/fd`, #447), so a parent swapped
// for a link in between is `link` too; elsewhere (macOS, Windows) it is not seen, and the
// host's validation of its own copy of an output is the real guard. An output opens
// write-only, so a Node grant of `--allow-fs-write` alone suffices.
//
// Errors (the cross-SDK contract): a grant of the wrong mode is `PLUGIN_PERMISSION_DENIED
// {perm: "fs", access}`; an output of the wrong size, truncated, a link or not a regular file
// is `PLUGIN_OUTPUT_INVALID {reason}` (the plugin's fault), the same of an input
// `PLUGIN_PROTOCOL {reason}` (the host's); an I/O failure is `PLUGIN_COMMAND_FAILED {reason:
// io, nodeCode}`. Details name the grant (`file`), never its path.
import { closeSync, constants, fstatSync, lstatSync, openSync, readlinkSync, readSync, realpathSync, writeSync } from "node:fs";
import { join } from "node:path";
import { codes, PluginError, toPluginError } from "./errors.ts";

/** A job file with its joined path: built by `roots.ts`, never public (no path reaches a plugin's code). */
export interface Grant {
  readonly name: string;
  readonly path: string;
  readonly mode: "read" | "write" | "readWrite";
  readonly bytes?: number;
  /**
   * The handle's root and the path under it, whose directories are checked for links, and the
   * root's real path (`realRoot`) for the post-open check where it could be read.
   */
  readonly under?: { readonly root: string; readonly path: string; readonly real?: string };
}

/** `O_NOFOLLOW` where the OS has it; Windows has none (`refuseLink` stands in there). */
const NOFOLLOW: number | undefined = constants.O_NOFOLLOW;
/** `O_NONBLOCK` where the OS has it (`roots.ts`' `NONBLOCK`; Windows has no FIFOs). */
const NONBLOCK: number = constants.O_NONBLOCK ?? 0;

/** An output's problem is the plugin's (`PLUGIN_OUTPUT_INVALID`); an input's the host's (`PLUGIN_PROTOCOL`). */
type Side = "input" | "output";
const fileError = (side: Side, file: string, reason: string, message: string, more: { [k: string]: unknown } = {}): PluginError =>
  new PluginError(side === "output" ? codes.PLUGIN_OUTPUT_INVALID : codes.PLUGIN_PROTOCOL, message, { file, reason, ...more });

const modeError = (file: string, access: "read" | "write"): PluginError =>
  new PluginError(codes.PLUGIN_PERMISSION_DENIED, `${file} is not granted for ${access === "read" ? "reading" : "writing"}`, { perm: "fs", access, file });

/** A failure of `fs` on a grant: a link (`ELOOP`), Node's permission model, or I/O. */
function fsError(e: unknown, side: Side, file: string): PluginError {
  if (e instanceof PluginError) return e;
  const code = typeof e === "object" && e !== null ? (e as { code?: unknown }).code : undefined;
  // `O_NOFOLLOW` on a final symlink: ELOOP (Linux, macOS), EMLINK (FreeBSD).
  if (code === "ELOOP" || code === "EMLINK") return fileError(side, file, "link", `${file} is a link`);
  if (code === "ERR_ACCESS_DENIED") return toPluginError(e);
  const details: { [k: string]: unknown } = { file, reason: "io" };
  if (typeof code === "string") details["nodeCode"] = code;
  return new PluginError(codes.PLUGIN_COMMAND_FAILED, `${file} could not be ${side === "input" ? "read" : "written"}${typeof code === "string" ? ` (${code})` : ""}`, details);
}

/**
 * Refuses `path` when it is a link (Windows reports a junction as one too). Only where the OS
 * has no `O_NOFOLLOW`: it is a check before the open, so a link swapped in between is not
 * seen; the host's validation of its own copy of an output is the real guard.
 */
export function refuseLink(path: string, side: Side, file: string): void {
  let isLink: boolean;
  try {
    isLink = lstatSync(path).isSymbolicLink();
  } catch (e) {
    throw fsError(e, side, file);
  }
  if (isLink) throw fileError(side, file, "link", `${file} is a link`);
}

/**
 * Throws `link()` when a directory of `path` below `root` is a link (each `lstat`ed from the
 * root down; with `last`, the final segment too). An `lstat` failure is thrown as it is, for
 * the caller to name. The check runs before the open: on Linux `openedPathMatches` then holds
 * the descriptor to the path, elsewhere a link swapped in between is not seen.
 */
export function refuseLinkedParents(root: string, path: string, link: () => PluginError, last = false): void {
  const segments = path.split("/");
  if (!last) segments.pop();
  let at = root;
  for (const s of segments) {
    at = join(at, s);
    if (lstatSync(at).isSymbolicLink()) throw link();
  }
}

/** `root`'s real path (taken once per job by `JobFiles`), or `undefined` when it cannot be read. */
export function realRoot(root: string): string | undefined {
  try {
    return realpathSync(root);
  } catch {
    return undefined;
  }
}

/**
 * Linux only: whether the descriptor `fd` is the file at `expected` (the root's real path and
 * the segments under it), by `/proc/self/fd/<fd>`, the kernel's name for what was opened: a
 * parent swapped for a link after the `lstat` walk is seen here. `undefined` where that cannot
 * be read (another OS, no `/proc`, Node's permission model): the walk then stands alone,
 * never failing the open.
 */
export function openedPathMatches(fd: number, expected: string): boolean | undefined {
  if (process.platform !== "linux") return undefined;
  try {
    return readlinkSync(`/proc/self/fd/${fd}`) === expected;
  } catch {
    return undefined;
  }
}

function openChecked(grant: Grant, flags: number, side: Side): { readonly fd: number; readonly size: number } {
  const linked = (): PluginError => fileError(side, grant.name, "link", `${grant.name} is a link`);
  if (grant.under !== undefined) {
    try {
      refuseLinkedParents(grant.under.root, grant.under.path, linked);
    } catch (e) {
      throw fsError(e, side, grant.name);
    }
  }
  if (NOFOLLOW === undefined) refuseLink(grant.path, side, grant.name);
  const notRegular = (): PluginError => fileError(side, grant.name, "notRegular", `${grant.name} is not a regular file`);
  let fd: number;
  try {
    fd = openSync(grant.path, flags | NONBLOCK | (NOFOLLOW ?? 0));
  } catch (e) {
    // A FIFO with no reader opened for writing, a socket, a device with no driver; a directory
    // opened for writing (an output: `EISDIR`, Windows included, as `roots.ts` answers).
    const code = (e as { code?: unknown }).code;
    if (code === "ENXIO" || code === "EISDIR") throw notRegular();
    throw fsError(e, side, grant.name);
  }
  try {
    const under = grant.under;
    if (under?.real !== undefined && openedPathMatches(fd, join(under.real, ...under.path.split("/"))) === false) throw linked();
    const st = fstatSync(fd);
    if (!st.isFile()) throw notRegular();
    // `fin-shm`'s `hardLinked`, which the Rust SDK reports as `link`.
    if (side === "input" && st.nlink !== 1) throw fileError(side, grant.name, "link", `${grant.name} has more than one link`);
    if (grant.bytes !== undefined && st.size !== grant.bytes) throw fileError(side, grant.name, "size", `${grant.name} is not its declared size`, { declared: grant.bytes, got: st.size });
    return { fd, size: st.size };
  } catch (e) {
    closeSync(fd);
    throw fsError(e, side, grant.name);
  }
}

/** An input file, read by position only. */
export class InputFile {
  readonly name: string;
  readonly size: number;
  #fd: number | undefined;

  constructor(grant: Grant) {
    if (grant.mode === "write") throw modeError(grant.name, "read");
    const { fd, size } = openChecked(grant, constants.O_RDONLY, "input");
    this.name = grant.name;
    this.size = size;
    this.#fd = fd;
  }

  /** Up to `length` bytes at `offset` (fewer only at the end of the file); a file that shrank is `truncated`. */
  read(offset: number, length: number): Uint8Array {
    const fd = this.#open();
    if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(length) || offset < 0 || length < 0) throw new RangeError("offset and length are non-negative integers");
    const n = Math.max(0, Math.min(length, this.size - offset));
    const buf = new Uint8Array(n);
    let done = 0;
    while (done < n) {
      let got: number;
      try {
        got = readSync(fd, buf, done, n - done, offset + done);
      } catch (e) {
        throw fsError(e, "input", this.name);
      }
      if (got === 0) throw fileError("input", this.name, "truncated", `${this.name} is shorter than when it was opened`);
      done += got;
    }
    return buf;
  }

  close(): void {
    if (this.#fd !== undefined) closeSync(this.#fd);
    this.#fd = undefined;
  }

  #open(): number {
    if (this.#fd === undefined) throw new Error(`${this.name} is closed`);
    return this.#fd;
  }
}

/** An output file of a declared size: writes land inside it, never past its end. */
export class OutputFile {
  readonly name: string;
  readonly size: number;
  #fd: number | undefined;

  constructor(grant: Grant) {
    if (grant.mode === "read") throw modeError(grant.name, "write");
    if (grant.bytes === undefined) throw fileError("output", grant.name, "size", `${grant.name} has no declared size`);
    const { fd, size } = openChecked(grant, constants.O_WRONLY, "output");
    this.name = grant.name;
    this.size = size;
    this.#fd = fd;
  }

  /** Writes all of `bytes` at `offset`; a write past the declared size is refused, nothing written. */
  write(offset: number, bytes: Uint8Array): void {
    if (this.#fd === undefined) throw new Error(`${this.name} is closed`);
    if (!Number.isSafeInteger(offset) || offset < 0 || offset + bytes.length > this.size) {
      throw fileError("output", this.name, "size", `a write to ${this.name} passes its declared size`, { declared: this.size, offset, length: bytes.length });
    }
    let done = 0;
    try {
      while (done < bytes.length) done += writeSync(this.#fd, bytes, done, bytes.length - done, offset + done);
    } catch (e) {
      throw fsError(e, "output", this.name);
    }
  }

  /** Closes the file; one that is no longer its declared size is `truncated`. */
  close(): void {
    const fd = this.#fd;
    if (fd === undefined) return;
    this.#fd = undefined;
    let size: number;
    try {
      size = fstatSync(fd).size;
    } catch (e) {
      throw fsError(e, "output", this.name);
    } finally {
      closeSync(fd);
    }
    if (size !== this.size) throw fileError("output", this.name, "truncated", `${this.name} is no longer its declared size`, { declared: this.size, got: size });
  }
}
