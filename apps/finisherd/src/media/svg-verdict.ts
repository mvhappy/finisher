// `media.svgVerdict` (6F Task 10, Decision 16): the `media.svgCheck` verdict of an SVG asset's
// **current bytes**, for a client that rasterises SVG itself (the preview's raster worker). The
// asset comes from the branch's snapshot (kind `svg`, its fingerprint and file); the kept verdict
// of the fingerprint (`svg-check.ts`, the one store `asset.probe` and looks use) is looked up first,
// then the file is hashed (BLAKE3 through fin-node; finisherd never parses SVG, spec §11.2):
// - `pass` (with the raster the check drew) only when the check checked exactly these bytes: a
//   fingerprint samples a large file, so other bytes can share it; those are `fail` with
//   `ASSET_CHANGED` (terminal: a check of the same fingerprint would find the kept verdict, so the
//   asset must be probed again, `fin asset reprobe`), never the old pass;
// - `fail` with a failed check's code (`SVG_UNSAFE`, `SVG_INVALID`), starting nothing;
// - `checking` on a miss, after starting the server's own check of the file (`ensure`: the
//   system owner's job, as for a look), so the client asks again. **A check that ends without a
//   verdict is a terminal answer** for [`SVG_VERDICT_RETRY_MS`] (review S2), never a `checking`
//   forever: the file's fingerprint moved (`fail`, `ASSET_CHANGED`), or no worker could check it, it
//   hung or was interrupted (`SVG_UNCHECKED {reason, retryable, retryAfterMs}`); after that window a
//   poll starts a check again. A server with no media checks at all fails the same way.
// `blake3` is always the current bytes': the client draws only bytes whose BLAKE3 is a pass's.
// Hashes are kept by file identity (device, inode, size, mtime in ns), and files are read and
// hashed one at a time, so polling re-reads nothing and many SVGs never stack up on the event loop.
import { open } from "node:fs/promises";
import type { FileHandle } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { EnsureOutcome, SvgChecks, SvgVerdict } from "./svg-check.ts";

/** The largest SVG read (the workers' `READ_LIMIT`, `fin-workers/src/media/svgs.rs`). */
export const SVG_READ_LIMIT = 256 * 1024 * 1024;
/** How long a check that ended without a verdict answers for its fingerprint before one is tried again. */
export const SVG_VERDICT_RETRY_MS = 30_000;
/** File hashes kept (least recently used out first). */
const HASHES_KEPT = 1024;
/** Check outcomes kept (oldest out first). */
const OUTCOMES_KEPT = 4096;

export interface SvgVerdictDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch" | "snapshot" | "dirOf">;
  /** `media.svgCheck`'s verdicts; absent: no check can start (`SVG_UNCHECKED`). */
  readonly checks?: Pick<SvgChecks, "verdict" | "ensure"> | undefined;
  /** The digest of a file's bytes (tests); default fin-node's BLAKE3. */
  readonly digest?: (bytes: Uint8Array) => string;
  /** The clock (tests). */
  readonly now?: () => number;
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

/** `f`'s bytes, whole: `MEDIA_LIMIT {limit: svgBytes}` past [`SVG_READ_LIMIT`]. */
async function readBounded(f: FileHandle, size: bigint): Promise<Uint8Array> {
  if (size > BigInt(SVG_READ_LIMIT)) throw finError("MEDIA_LIMIT", `the SVG is ${size} bytes, past ${SVG_READ_LIMIT}`, { limit: "svgBytes", value: Number(size) });
  return f.readFile();
}

/** The BLAKE3 (hex) of the file at `path`, read whole: `MEDIA_LIMIT {limit: svgBytes}` past [`SVG_READ_LIMIT`]. */
export async function blake3File(path: string): Promise<string> {
  const f = await open(path, "r");
  try {
    const bytes = await readBounded(f, (await f.stat({ bigint: true })).size);
    return (await blake3Digest())(bytes);
  } finally {
    await f.close();
  }
}

/** A file that cannot be read: `ORIGINALS_MISSING {asset, reason}`, its path kept out (as the look's). */
function unreadable(asset: string, e: unknown): FinError {
  if (isObj(e) && e._tag === "FinError") return e as unknown as FinError;
  const code = isObj(e) ? e.code : undefined;
  const reason = code === "ENOENT" || code === "ENOTDIR" ? "notFound" : "io";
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
  /** BLAKE3 by `dev:ino:size:mtimeNs`, most recently used last. */
  const hashes = new Map<string, string>();
  /** One file read and hashed at a time. */
  let hashing: Promise<unknown> = Promise.resolve();
  /** Each fingerprint's last background check: running, or how it ended and when. */
  const outcomes = new Map<string, { readonly running: Promise<EnsureOutcome> } | { readonly ended: EnsureOutcome; readonly at: number }>();

  const hashOf = async (path: string): Promise<string> => {
    const f = await open(path, "r");
    try {
      const st = await f.stat({ bigint: true });
      const key = `${st.dev}:${st.ino}:${st.size}:${st.mtimeNs}`;
      const hit = hashes.get(key);
      if (hit !== undefined) {
        hashes.delete(key);
        hashes.set(key, hit);
        return hit;
      }
      const work = hashing.then(async () => {
        const digest = deps.digest ?? (await blake3Digest());
        return digest(await readBounded(f, st.size));
      });
      hashing = work.catch(() => undefined);
      const h = await work;
      hashes.set(key, h);
      if (hashes.size > HASHES_KEPT) hashes.delete(hashes.keys().next().value as string);
      return h;
    } finally {
      await f.close();
    }
  };

  const start = (checks: Pick<SvgChecks, "ensure">, fingerprint: string, path: string) => {
    const running = checks.ensure(fingerprint, path).catch((): EnsureOutcome => ({ kind: "unchecked", error: unchecked(fingerprint, "failed", SVG_VERDICT_RETRY_MS) }));
    outcomes.delete(fingerprint);
    outcomes.set(fingerprint, { running });
    if (outcomes.size > OUTCOMES_KEPT) outcomes.delete(outcomes.keys().next().value as string);
    void running.then((ended) => {
      const cur = outcomes.get(fingerprint);
      if (cur !== undefined && "running" in cur && cur.running === running) outcomes.set(fingerprint, { ended, at: now() });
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
      if (a.kind !== "svg" || typeof a.fingerprint !== "string" || typeof a.path !== "string") {
        return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${req.asset} is not an SVG asset`, { asset: req.asset, kind: a.kind ?? null }, "ask for the verdict of an svg asset"));
      }
      const fingerprint = a.fingerprint;
      const dir = deps.registry.dirOf(req.projectId);
      const path = isAbsolute(a.path) || dir === undefined ? a.path : join(dir, a.path);
      const checks = deps.checks;
      if (checks === undefined) return yield* Effect.fail(unchecked(fingerprint, "workerUnavailable", SVG_VERDICT_RETRY_MS));
      // The verdict first: a pass needs the hash, a miss may need nothing but its last outcome.
      let v: SvgVerdict | undefined = yield* Effect.promise(() => checks.verdict(fingerprint));
      if (v === undefined) {
        const last = outcomes.get(fingerprint);
        const ended = last !== undefined && "ended" in last && now() - last.at < SVG_VERDICT_RETRY_MS ? last : undefined;
        if (ended !== undefined) {
          const o = ended.ended;
          const left = SVG_VERDICT_RETRY_MS - (now() - ended.at);
          if (o.kind === "verdict") v = o.verdict;
          else if (o.kind === "unchecked") {
            const d = isObj(o.error.details) ? o.error.details : {};
            return yield* Effect.fail(unchecked(fingerprint, typeof d.reason === "string" ? d.reason : "failed", left, o.error.code === "SVG_UNCHECKED" ? undefined : o.error.code));
          } else if (o.kind === "backedOff") return yield* Effect.fail(unchecked(fingerprint, "backedOff", left));
          else {
            const blake3 = yield* Effect.tryPromise({ try: () => hashOf(path), catch: (e) => unreadable(req.asset, e) });
            return { state: "fail", blake3, code: "ASSET_CHANGED" } as const;
          }
        }
      }
      const blake3 = yield* Effect.tryPromise({ try: () => hashOf(path), catch: (e) => unreadable(req.asset, e) });
      if (v === undefined) {
        const last = outcomes.get(fingerprint);
        if (last === undefined || !("running" in last)) start(checks, fingerprint, path);
        return { state: "checking", blake3 } as const;
      }
      if (!v.ok) return { state: "fail", blake3, code: v.error.code } as const;
      if (v.result.blake3 !== blake3) return { state: "fail", blake3, code: "ASSET_CHANGED" } as const;
      return { state: "pass", blake3, raster: { width: v.result.raster.width, height: v.result.raster.height } } as const;
    });

  return { answer };
}
