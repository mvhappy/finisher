// A project's configuration files read in the path worker (#530 re-check; `file-cache.ts`
// `prefetchFiles`): every decision reads `finisher.rules.json` and `finisher.remembered.json`, and
// a project on a mount that does not answer must cost a worker its deadline, never block the event
// loop. The read is `file-cache.ts`'s, split: the worker opens, `fstat`s and reads; the main thread
// parses and keeps (no `effect` here, `cli-overlap-core.ts`'s rule). The bytes cross only when the
// file's key (`path, ino, size, mtime, ctime`) differs from the one the main thread holds. Each
// path is `lstat`ed through the job's file system first (`path-worker-serve.ts`: traced and
// avoiding stuck places), where a dead mount blocks.
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync } from "node:fs";
import type { PathEnv } from "./cli-kernel.ts";

/** One file to read: its path, the key the main thread holds (none: read it), whether it must be a regular file itself (no link), its cap. */
export interface FileAsk {
  readonly path: string;
  readonly known?: string;
  readonly regular?: true;
  readonly max: number;
}

/** What a read found: nothing there, an error, not a regular file, or the file's key, whether it changed too recently to keep (`RACY_MS`), and its bytes unless the key is the one held. */
export type FileGot = { readonly absent: true } | { readonly error: string } | { readonly notRegular: true } | { readonly key: string; readonly racy: boolean; readonly bytes?: Uint8Array };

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
    if (key === ask.known && !racy) return { key, racy };
    const bytes = readFileSync(fd);
    if (bytes.length > ask.max) return { error: `larger than ${ask.max} bytes` };
    return { key, racy, bytes };
  } catch (e) {
    return { error: String(codeOf(e) ?? "error") };
  } finally {
    closeSync(fd);
  }
}
