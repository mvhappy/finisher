// The preview harness route (6F plan Decision 24): `finisherd --preview-harness <dir>` serves the
// files of `<dir>` at `/harness/` (`/harness/` itself is `index.html`) so the harness page is
// cross-origin isolated (`SharedArrayBuffer`, high-resolution timers): every answer carries
// `Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp` and
// `Cross-Origin-Resource-Policy: same-origin`; media stays same-origin, so its own `CORP:
// same-origin` holds. Off by default. A remote listener serves it only with
// `--preview-harness-remote` (Batch H's remote rows): the route needs no credential, so without
// the flag a remote listener answers 404 and the server says why once. Headers for the real app
// are sub-project 9's.
//
// Checked in order: the listener's `Host` and `Origin` (403, as the media route); `GET` or `HEAD`
// (405); the path: each segment percent-decoded, and refused (one 404) when empty, `.` or `..`,
// starting with a dot, or holding `/`, `\`, `:` or NUL once decoded; the last segment's extension
// must be one of `HARNESS_TYPES` exactly (that table is the `Content-Type`). A request that passes
// those is one the server serves, so its socket leaves the pre-upgrade pool and its header
// timeout (`authorised`, as a media stream's): a slow transfer or a reused keep-alive socket is
// not cut. Such streams are capped on their own (`MAX_HARNESS_STREAMS` a listener: past it a
// 503, nothing served), and one whose reader stops reading for `HARNESS_STALL_MS` is cut off; the
// file is streamed in chunks, never held whole. Then the file, links resolved, must be inside
// `<dir>` (also resolved) and a regular file, opened without following a link, checked (its
// device and inode) to be the file that resolved, and resolved again to the same path after the
// open. Nothing is listed, nothing is cached, nothing is served from outside `<dir>`; `finisherd`
// reads the bytes and parses none (spec §11.2).
//
// `<dir>` is trusted: it is the developer's own build folder, named on the command line. Node has
// no `openat` or `RESOLVE_BENEATH`, so the checks above narrow, but cannot close, the window in
// which someone who can write inside `<dir>` swaps a path component for a link out of it.
import { constants, statSync } from "node:fs";
import { open, realpath, stat } from "node:fs/promises";
import type { IncomingMessage, ServerResponse } from "node:http";
import { join, sep } from "node:path";
import { hostAllowed, type ListenerPolicy, originAllowed } from "./policy.ts";
import { realPathNative } from "../real-path.ts";

export const HARNESS_PREFIX = "/harness/";

/** The only files served, by extension, and their `Content-Type`. */
export const HARNESS_TYPES: Readonly<Record<string, string>> = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
});

/** What `--preview-harness <dir>` (and `--preview-harness-remote`) set. */
export interface PreviewHarnessOptions {
  readonly dir: string;
  /** Served on a remote listener too. */
  readonly remote?: boolean;
}

/** Whether `url` (a request target) is the harness route's. */
export function isHarnessRequest(url: string | undefined): boolean {
  return url !== undefined && (url.startsWith(HARNESS_PREFIX) || url === "/harness" || url.startsWith("/harness?"));
}

/** `<dir>` checked for `--preview-harness`: an existing folder, links resolved; else throws. */
export function harnessDirOf(dir: string): string {
  let real: string;
  try {
    real = realPathNative(dir);
  } catch {
    throw new Error(`--preview-harness: ${dir} does not exist`);
  }
  if (!statSync(real).isDirectory()) throw new Error(`--preview-harness: ${dir} is not a folder`);
  return real;
}

const ISOLATION = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
} as const;
const PLAIN = { "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" } as const;
/** The largest file served (the main wasm build is at most 12 MiB, plan Task 3). */
export const MAX_HARNESS_FILE = 64 * 1024 * 1024;
const NO_FOLLOW = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);
/** Harness streams at most on one listener. */
export const MAX_HARNESS_STREAMS = 16;
/** A reader that reads nothing for this long is cut off. */
export const HARNESS_STALL_MS = 60_000;
const READ_CHUNK = 256 * 1024;

/** What a listener's harness streams may take (tests lower them). */
export interface HarnessLimits {
  readonly maxStreams?: number;
  readonly stallMs?: number;
}

function answer(res: ServerResponse, status: number, extra: Record<string, string> = {}): void {
  res.writeHead(status, { ...PLAIN, "Content-Length": "0", Connection: "close", ...extra });
  res.end();
}

/** The decoded segments under `/harness/` (`index.html` for the folder itself), or `undefined`. */
export function harnessSegments(url: string): string[] | undefined {
  const target = url.split(/[?#]/, 1)[0]!;
  if (!target.startsWith(HARNESS_PREFIX)) return undefined;
  const raw = target.slice(HARNESS_PREFIX.length);
  if (raw === "") return ["index.html"];
  const out: string[] = [];
  for (const part of raw.split("/")) {
    let s: string;
    try {
      s = decodeURIComponent(part);
    } catch {
      return undefined;
    }
    if (s === "" || s.startsWith(".") || /[/\\:\0]/.test(s)) return undefined;
    out.push(s);
  }
  return out;
}

/** The `Content-Type` of the file named `name`, from `HARNESS_TYPES` only. */
function typeOf(name: string): string | undefined {
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? undefined : HARNESS_TYPES[name.slice(dot)];
}

/**
 * The harness handler of a listener under `policy`, or `undefined` when the harness is off (no
 * `options`) or refused there (a remote listener without `remote`, logged once per listener).
 */
export function makeHarness(
  options: PreviewHarnessOptions | undefined,
  policy: ListenerPolicy,
  log: (message: string) => void = () => undefined,
  limits: HarnessLimits = {},
): ((req: IncomingMessage, res: ServerResponse, authorised: () => void) => void) | undefined {
  if (options === undefined) return undefined;
  if (policy.name === "remote" && options.remote !== true) {
    log("the preview harness is not served on the remote listener: start finisherd with --preview-harness-remote to serve it there");
    return undefined;
  }
  let root: string | undefined;
  try {
    root = harnessDirOf(options.dir);
  } catch (e) {
    log(`the preview harness is not served: ${(e as Error).message}`);
    return undefined;
  }
  const base = root;
  const maxStreams = limits.maxStreams ?? MAX_HARNESS_STREAMS;
  const stallMs = limits.stallMs ?? HARNESS_STALL_MS;
  let streams = 0;
  return (req, res, authorised) => {
    const host = typeof req.headers.host === "string" ? req.headers.host : undefined;
    const origin = typeof req.headers.origin === "string" ? req.headers.origin : undefined;
    if (!hostAllowed(policy, host) || !originAllowed(policy, origin)) return answer(res, 403);
    const method = (req.method ?? "GET").toUpperCase();
    if (method !== "GET" && method !== "HEAD") return answer(res, 405, { Allow: "GET, HEAD" });
    const segments = harnessSegments(req.url ?? "");
    const type = segments === undefined ? undefined : typeOf(segments[segments.length - 1]!);
    if (segments === undefined || type === undefined) return answer(res, 404);
    // Full: nothing served, and the socket stays in the pre-upgrade pool.
    if (streams >= maxStreams) return answer(res, 503, { "Retry-After": "5" });
    streams++;
    authorised();
    void serve(base, segments, type, res, method === "HEAD", stallMs)
      .catch(() => (res.headersSent ? res.destroy() : answer(res, 404)))
      .finally(() => streams--);
  };
}

/** Resolves when `res` drains (true), closes, or `stallMs` passes (then it is cut off). */
function drained(res: ServerResponse, stallMs: number): Promise<boolean> {
  return new Promise((resolve) => {
    if (res.destroyed) return resolve(false);
    const done = (ok: boolean) => {
      clearTimeout(timer);
      res.off("drain", onDrain);
      res.off("close", onClose);
      resolve(ok);
    };
    const onDrain = () => done(true);
    const onClose = () => done(false);
    const timer = setTimeout(() => {
      res.destroy();
      done(false);
    }, stallMs);
    res.once("drain", onDrain);
    res.once("close", onClose);
  });
}

async function serve(root: string, segments: string[], type: string, res: ServerResponse, head: boolean, stallMs: number): Promise<void> {
  // Links resolved, the file must still be inside the folder (a link out of it is a 404).
  const path = join(root, ...segments);
  const real = await realpath(path).catch(() => undefined);
  if (real === undefined || !real.startsWith(root + sep)) return answer(res, 404);
  const fh = await open(real, NO_FOLLOW).catch(() => undefined);
  if (fh === undefined) return answer(res, 404);
  try {
    const st = await fh.stat();
    // The file opened is the one that resolved (no swap between the two), and the path still resolves there.
    const resolved = await stat(real).catch(() => undefined);
    if (resolved === undefined || resolved.dev !== st.dev || resolved.ino !== st.ino) return answer(res, 404);
    if ((await realpath(path).catch(() => undefined)) !== real) return answer(res, 404);
    if (!st.isFile() || st.size > MAX_HARNESS_FILE) return answer(res, 404);
    res.writeHead(200, { ...PLAIN, ...ISOLATION, "Content-Type": type, "Content-Length": String(st.size) });
    if (head) return void res.end();
    let sent = 0;
    const buf = Buffer.alloc(Math.min(READ_CHUNK, Math.max(1, st.size)));
    while (sent < st.size) {
      const { bytesRead } = await fh.read(buf, 0, Math.min(buf.length, st.size - sent), sent);
      // Shorter than it said: the length promised cannot be sent, so the client must see an abort.
      if (bytesRead === 0) return void res.destroy();
      sent += bytesRead;
      // A copy: the buffer is read into again while the socket may still hold this chunk.
      if (!res.write(Buffer.from(buf.subarray(0, bytesRead))) && !(await drained(res, stallMs))) return;
    }
    res.end();
  } finally {
    await fh.close().catch(() => undefined);
  }
}
