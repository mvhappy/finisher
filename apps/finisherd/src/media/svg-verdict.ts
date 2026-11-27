// `media.svgVerdict` (6F Task 10, Decision 16): the `media.svgCheck` verdict of an SVG asset's
// **current bytes**, for a client that rasterises SVG itself (the preview's raster worker). The
// asset comes from the branch's snapshot (kind `svg`, its fingerprint and file); the file is hashed
// (BLAKE3 through fin-node; finisherd never parses SVG, spec §11.2) and the kept verdict of those
// bytes is looked up (`svg-check.ts`, the one store `asset.probe` and looks use, kept by the staged
// bytes' BLAKE3, 6D Decision 29):
// - `pass` (with the raster the check drew) only for a pass of exactly these bytes: a fingerprint
//   samples a large file, so other bytes can share it, and their pass is never these bytes';
// - `fail` with a failed check's code (`SVG_UNSAFE`, `SVG_INVALID`), starting nothing: only these
//   bytes' own kept failure (a failure names no bytes, so one a check of other bytes ended with is not);
// - `checking` on a miss, after starting the server's own check of the file (`ensure` given these
//   bytes' BLAKE3: the system owner's job, as for a look, but a pass of other bytes sharing the
//   fingerprint never stops it), so the client asks again. **A check that ends without a
//   verdict is a terminal answer** for [`SVG_VERDICT_RETRY_MS`] (review S2), never a `checking`
//   forever: the file's fingerprint moved (`fail`, `ASSET_CHANGED`), or no worker could check it, it
//   hung or was interrupted (`SVG_UNCHECKED {reason, retryable, retryAfterMs}`); after that window a
//   poll starts a check again. A server with no media checks at all fails the same way. A check
//   whose pass is of other bytes (the file changed while it was staged) is `ASSET_CHANGED` too;
//   one whose failure is (a failure names no bytes) is no answer: these bytes' check starts.
// `blake3` is always the current bytes': the client draws only bytes whose BLAKE3 is a pass's.
// **Faces** (#275): the verdict answered is the one for the faces the client converts with, and
// the client's raster (fin-wasm's `rasterSvg`) converts with none, so it is the faceless verdict
// (`checks.verdict(blake3)`) and the check started is a faceless one; a verdict kept only for a
// project's pinned faces is never answered here. A client given pinned faces would need them in
// the request or the answer (open question, spec §28).
// Hashes are kept by file identity (device, inode, size, mtime and ctime in ns), and only for a file
// whose newest stamp was older than [`SVG_STAMP_GRANULARITY_MS`] when its read started (git's racy
// index rule, #277): a same-size rewrite in the stamp's own tick (FAT's 2 s, exFAT's 10 ms, a kernel
// tick) keeps the identity, so a file changed that lately is hashed again on each poll; any later
// rewrite moves the stamp. The identity must also have been seen unchanged for more than the
// granularity on the monotonic clock (#600), so a step of the wall clock (NTP), or a file server's
// clock running behind this host's, settles no racy file (the wall-clock rule is kept beside it as
// belt and braces); a stamp ahead of the wall clock (`touch -d`, an extracted archive, a file server
// ahead) is settled by that observation alone, not hashed on every poll until its date. So a file is
// read and hashed twice before its hash is kept (again after its hash leaves the cache). Identities seen and not yet settled are bounded ([`SVG_OBSERVATIONS_KEPT`],
// oldest out first: one pushed out is only seen afresh). A stale stat a network file system's
// attribute cache returns (`acregmin`/`actimeo`) after another client's rewrite is not seen. Files are read
// and hashed one at a time (concurrent polls of one file share one read), each read at most
// `SVG_READ_LIMIT + 1` bytes and under a deadline that fails that request only and frees the queue
// (review N1): polling re-reads no settled file, and a stalled file system holds up no other
// verdict.
// Only a regular file is read (as 6D's look, `svg-check.ts`): a link, a FIFO or a device is never
// opened here (`lstat`, then `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY` and the handle's own stat for one
// swapped in), so no open waits on a pool thread past the deadline, no link is hashed at its target
// and no terminal becomes the daemon's controlling one;
// it is `ORIGINALS_MISSING {reason: io}`, as any file that cannot be read.
import { constants } from "node:fs";
import { lstat, open } from "node:fs/promises";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { EnsureOutcome, SvgChecks } from "./svg-check.ts";
import type { SvgVerdict } from "./svg-check-verdict.ts";
import { assetFile } from "./roots.ts";
import { isBusy, ORIGINAL_FS, type OriginalFs } from "./original-fs.ts";

/** The largest SVG read (the workers' `READ_LIMIT`, `fin-workers/src/media/svgs.rs`). */
export const SVG_READ_LIMIT = 256 * 1024 * 1024;
/** How long a check that ended without a verdict answers for its fingerprint before one is tried again. */
export const SVG_VERDICT_RETRY_MS = 30_000;
/** How long one file's stat, read and hash may take before that request fails (`ORIGINALS_MISSING {reason: timeout}`). */
export const SVG_READ_DEADLINE_MS = 10_000;
/**
 * The coarsest file-stamp tick met (FAT's 2 s; exFAT's 10 ms and a kernel tick are finer): a hash is
 * kept only for a file whose newest stamp was older than this when its read started (#277).
 */
export const SVG_STAMP_GRANULARITY_MS = 2_000;
/** File hashes kept (least recently used out first). */
const HASHES_KEPT = 1024;
/** File identities seen but not yet settled kept, for the monotonic half of the racy rule (oldest out first). */
export const SVG_OBSERVATIONS_KEPT = HASHES_KEPT;
/** Check outcomes kept (oldest out first). */
const OUTCOMES_KEPT = 4096;

export interface SvgVerdictDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch" | "snapshot" | "dirOf" | "rootsOf">;
  /** `media.svgCheck`'s verdicts; absent: no check can start (`SVG_UNCHECKED`). */
  readonly checks?: Pick<SvgChecks, "verdict" | "ensure"> | undefined;
  /** The digest of a file's bytes (tests); default fin-node's BLAKE3. */
  readonly digest?: (bytes: Uint8Array) => string;
  /** The file system (tests): `stat` (bigint) and a read of at most `limit + 1` bytes. */
  readonly fs?: Partial<SvgFs>;
  /** The read limit (tests); default [`SVG_READ_LIMIT`]. */
  readonly readLimit?: number;
  /** The read deadline (tests); default [`SVG_READ_DEADLINE_MS`]. */
  readonly readDeadlineMs?: number;
  /** The limiter the stat and the read run under (#218; tests: their own); default the process's. */
  readonly originals?: OriginalFs;
  /** The clock (tests). */
  readonly now?: () => number;
  /** The monotonic clock in ms (tests); default `performance.now`. */
  readonly monotonic?: () => number;
}

export interface SvgVerdictRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
}

/** What `media.svgVerdict` answers (`MediaSvgVerdictSuccess`). */
export interface SvgVerdictAnswer {
  readonly state: "pass" | "fail" | "checking";
  readonly blake3: string;
  readonly raster?: { readonly width: number; readonly height: number };
  readonly code?: string;
}

export interface SvgVerdicts {
  readonly answer: (req: SvgVerdictRequest) => Effect.Effect<SvgVerdictAnswer, FinError>;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

const blake3Digest = async (): Promise<(bytes: Uint8Array) => string> => (await import("@finisher/fin-node")).blake3Hex;

/** A file's identity, as the hash cache keys it. */
export interface FileId {
  readonly dev: bigint;
  readonly ino: bigint;
  readonly size: bigint;
  readonly mtimeNs: bigint;
  readonly ctimeNs: bigint;
}

export interface SvgFs {
  /** The file's identity, not following a link; anything but a regular file is refused. */
  readonly stat: (path: string) => Promise<FileId>;
  /** At most `limit + 1` bytes are read: more is `MEDIA_LIMIT {limit: svgBytes}`. `id`: the file stat'ed, refused if another is opened. */
  readonly read: (path: string, limit: number, id: FileId) => Promise<Uint8Array>;
}

/**
 * Not following a link, not waiting on a FIFO, never making a terminal swapped in after the lstat
 * the daemon's controlling one (as fin-probe's `open.rs`; Windows has none of these flags: 0, and
 * the lstat refuses a link, a FIFO and a device).
 */
export const ORIGINAL_FLAGS = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0) | (constants.O_NOCTTY ?? 0);

/** Read by the request's `unreadable` as `reason: io`. */
const notRegular = () => Object.assign(new Error("not a regular file"), { code: "ENOTREG" });

/** The default stat: `lstat`, so a link, a FIFO or a device is refused before anything opens it. */
async function lstatRegular(path: string): Promise<FileId> {
  const st = await lstat(path, { bigint: true });
  if (!st.isFile()) throw notRegular();
  return st;
}

const tooLarge = (bytes: number | bigint, limit: number): FinError =>
  finError("MEDIA_LIMIT", `the SVG is past ${limit} bytes`, { limit: "svgBytes", value: Number(bytes), maxBytes: limit });

/** The file's bytes, read in chunks, at most `limit + 1` of them (a file that grew after its stat is caught here, review N4). */
async function readUpTo(path: string, limit: number, id: FileId): Promise<Uint8Array> {
  const f = await open(path, ORIGINAL_FLAGS);
  try {
    // What was opened is the regular file stat'ed (a FIFO or another file swapped in is refused).
    const held = await f.stat({ bigint: true });
    if (!held.isFile() || held.dev !== id.dev || held.ino !== id.ino) throw notRegular();
    const chunks: Uint8Array[] = [];
    let total = 0;
    for (;;) {
      const buf = new Uint8Array(Math.min(1 << 20, limit + 1 - total));
      const { bytesRead } = await f.read(buf, 0, buf.length, null);
      if (bytesRead === 0) break;
      chunks.push(buf.subarray(0, bytesRead));
      total += bytesRead;
      if (total > limit) throw tooLarge(total, limit);
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const c of chunks) {
      out.set(c, at);
      at += c.length;
    }
    return out;
  } finally {
    await f.close();
  }
}

/** A file that cannot be read: `ORIGINALS_MISSING {asset, reason}`, its path kept out (as the look's). */
function unreadable(asset: string, e: unknown): FinError {
  if (isObj(e) && e._tag === "FinError" && !isBusy(e)) return e as unknown as FinError;
  const code = isObj(e) ? e.code : undefined;
  // A stalled volume (the limiter's `MEDIA_BUSY`, #218) is a timeout here: the answer names no path or mount.
  const reason = code === "ENOENT" || code === "ENOTDIR" ? "notFound" : isBusy(e) ? "timeout" : "io";
  return finError("ORIGINALS_MISSING", `asset ${asset}'s file cannot be read (${reason})`, { asset, reason }, "relink the asset's file, or add it again");
}

const unchecked = (fingerprint: string, reason: string, retryAfterMs: number, cause?: string): FinError =>
  finError(
    "SVG_UNCHECKED",
    `the SVG could not be checked (${reason})`,
    { fingerprint, reason, retryable: true, retryAfterMs, ...(cause === undefined ? {} : { cause }) },
    "ask again later; media workers check SVGs (fin status)",
  );

export function makeSvgVerdicts(deps: SvgVerdictDeps): SvgVerdicts {
  const now = deps.now ?? Date.now;
  const monotonic = deps.monotonic ?? (() => performance.now());
  const fs: SvgFs = { stat: deps.fs?.stat ?? lstatRegular, read: deps.fs?.read ?? readUpTo };
  const limit = deps.readLimit ?? SVG_READ_LIMIT;
  const deadline = deps.readDeadlineMs ?? SVG_READ_DEADLINE_MS;
  const originals = deps.originals ?? ORIGINAL_FS;
  /** `f`, a call on the original at `path`, under the shared limiter within the read deadline (#218). */
  const timed = <T>(path: string, f: () => Promise<T>): Promise<T> => originals.call(path, f, { deadlineMs: deadline });
  /** BLAKE3 by file identity, most recently used last. */
  const hashes = new Map<string, string>();
  /** The read of each file identity in progress: concurrent polls share it. */
  const reading = new Map<string, Promise<string>>();
  /** One file read and hashed at a time; a slot ends at its deadline even if the read never does. */
  let queue: Promise<unknown> = Promise.resolve();
  /** Each (fingerprint, file, BLAKE3)'s last background check (review N5): running, or how it ended and when. */
  const outcomes = new Map<string, { readonly running: Promise<EnsureOutcome> } | { readonly ended: EnsureOutcome; readonly at: number }>();

  /** When each file identity not yet settled was first seen (monotonic ms), oldest first. */
  const firstSeen = new Map<string, number>();
  /** How long (ms) the identity `key` has been seen unchanged, as of `at`. */
  const seenFor = (key: string, at: number): number => {
    const first = firstSeen.get(key);
    if (first !== undefined) return at - first;
    firstSeen.set(key, at);
    if (firstSeen.size > SVG_OBSERVATIONS_KEPT) firstSeen.delete(firstSeen.keys().next().value as string);
    return 0;
  };
  const keyOf = (id: FileId) => `${id.dev}:${id.ino}:${id.size}:${id.mtimeNs}:${id.ctimeNs}`;
  const cached = (key: string): string | undefined => {
    const hit = hashes.get(key);
    if (hit !== undefined) {
      hashes.delete(key);
      hashes.set(key, hit);
    }
    return hit;
  };
  /** The read and hash, in its queue slot: the cache checked again, the file opened and read there. */
  const job = async (path: string): Promise<string> => {
    const id = await fs.stat(path);
    const key = keyOf(id);
    const hit = cached(key);
    if (hit !== undefined) return hit;
    if (id.size > BigInt(limit)) throw tooLarge(id.size, limit);
    // A stamp in the granularity of the read's start, or an identity seen for less than it: a
    // rewrite after the read could share it (the racy rule, module docs), so the hash is not kept.
    // A stamp ahead of the wall clock is settled by the monotonic observation alone.
    const newest = id.mtimeNs > id.ctimeNs ? id.mtimeNs : id.ctimeNs;
    const nowNs = BigInt(Math.floor(now())) * 1_000_000n;
    const stampSettled = nowNs - newest > BigInt(SVG_STAMP_GRANULARITY_MS) * 1_000_000n || newest > nowNs;
    const settled = seenFor(key, monotonic()) > SVG_STAMP_GRANULARITY_MS && stampSettled;
    const bytes = await fs.read(path, limit, id);
    const h = (deps.digest ?? (await blake3Digest()))(bytes);
    // Kept only when the file is the one stat'ed before the read.
    if (settled && keyOf(await fs.stat(path)) === key) {
      hashes.set(key, h);
      firstSeen.delete(key);
      if (hashes.size > HASHES_KEPT) hashes.delete(hashes.keys().next().value as string);
    }
    return h;
  };
  const hashOf = async (path: string): Promise<string> => {
    const key = keyOf(await timed(path, () => fs.stat(path)));
    const hit = cached(key);
    if (hit !== undefined) return hit;
    const joined = reading.get(key);
    if (joined !== undefined) return joined;
    const run = queue.then(() => timed(path, () => job(path)));
    queue = run.catch(() => undefined);
    reading.set(key, run);
    void run.finally(() => reading.get(key) === run && reading.delete(key)).catch(() => undefined);
    return run;
  };

  const start = (checks: Pick<SvgChecks, "ensure">, at: string, fingerprint: string, path: string, blake3: string) => {
    const running = checks.ensure(fingerprint, path, blake3).catch((): EnsureOutcome => ({ kind: "unchecked", error: unchecked(fingerprint, "failed", SVG_VERDICT_RETRY_MS) }));
    outcomes.delete(at);
    outcomes.set(at, { running });
    if (outcomes.size > OUTCOMES_KEPT) outcomes.delete(outcomes.keys().next().value as string);
    void running.then((ended) => {
      const cur = outcomes.get(at);
      if (cur !== undefined && "running" in cur && cur.running === running) outcomes.set(at, { ended, at: now() });
    });
  };

  const answer = (req: SvgVerdictRequest): Effect.Effect<SvgVerdictAnswer, FinError> =>
    Effect.gen(function* () {
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const assets = isObj(snap.project) && isObj(snap.project.assets) ? snap.project.assets : {};
      const a = Object.hasOwn(assets, req.asset) ? assets[req.asset] : undefined;
      if (!isObj(a)) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${branch}`, { asset: req.asset, branch }, "use the id of an existing asset"));
      if (a.kind !== "svg" || typeof a.fingerprint !== "string") {
        return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${req.asset} is not an SVG asset`, { asset: req.asset, kind: typeof a.kind === "string" ? a.kind : null }, "ask for the verdict of an svg asset"));
      }
      const fingerprint = a.fingerprint;
      const path = yield* assetFile(deps.registry, req.projectId, req.asset, a);
      const checks = deps.checks;
      if (checks === undefined) return yield* Effect.fail(unchecked(fingerprint, "workerUnavailable", SVG_VERDICT_RETRY_MS));
      const blake3 = yield* Effect.tryPromise({ try: () => hashOf(path), catch: (e) => unreadable(req.asset, e) });
      // The kept verdict of these bytes; on a miss, how their last check ended.
      let v: SvgVerdict | undefined = yield* Effect.promise(() => checks.verdict(blake3));
      const at = `${fingerprint}\0${path}\0${blake3}`;
      if (v === undefined) {
        const last = outcomes.get(at);
        const ended = last !== undefined && "ended" in last && now() - last.at < SVG_VERDICT_RETRY_MS ? last : undefined;
        if (ended !== undefined) {
          const o = ended.ended;
          const left = SVG_VERDICT_RETRY_MS - (now() - ended.at);
          // A pass names its bytes (compared below); a failure does not, so only these bytes' own
          // kept failure (`checks.verdict` above) answers: one that ended with another's starts a check again.
          switch (o.kind) {
            case "verdict":
              v = o.verdict?.ok === true ? o.verdict : undefined;
              break;
            case "unchecked": {
              const d = isObj(o.error.details) ? o.error.details : {};
              // The check's own cause (`WAIT_TIMEOUT`, `WORKER_UNAVAILABLE`, …) when it recorded one (review N7).
              const cause = typeof d.cause === "string" ? d.cause : o.error.code === "SVG_UNCHECKED" ? undefined : o.error.code;
              return yield* Effect.fail(unchecked(fingerprint, typeof d.reason === "string" ? d.reason : "failed", left, cause));
            }
            case "backedOff":
              return yield* Effect.fail(unchecked(fingerprint, "backedOff", left));
            case "changed":
              return { state: "fail", blake3, code: "ASSET_CHANGED" } as const;
            case "notStarted":
              // Only a look's check waits in the looks' queue (#568), never one given these bytes:
              // no answer, so a check of them starts below.
              break;
            default:
              return o satisfies never;
          }
        }
      }
      if (v === undefined) {
        const last = outcomes.get(at);
        if (last === undefined || !("running" in last)) start(checks, at, fingerprint, path, blake3);
        return { state: "checking", blake3 } as const;
      }
      if (!v.ok) return { state: "fail", blake3, code: v.error.code } as const;
      if (v.result.blake3 !== blake3) return { state: "fail", blake3, code: "ASSET_CHANGED" } as const;
      return { state: "pass", blake3, raster: { width: v.result.raster.width, height: v.result.raster.height } } as const;
    });

  return { answer };
}
