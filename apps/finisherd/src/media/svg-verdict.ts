// `media.svgVerdict` (6F Task 10, Decision 16): the `media.svgCheck` verdict of an SVG asset's
// **current bytes**, for a client that rasterises SVG itself (the preview's raster worker). The
// asset comes from the branch's snapshot (kind `svg`, its fingerprint and file); the file is read
// and hashed (BLAKE3 through fin-node; finisherd never parses SVG, spec §11.2), and the kept
// verdict of the fingerprint (`svg-check.ts`, the one store `asset.probe` and looks use) answers:
// - `pass` (with the raster the check drew) only when the check checked exactly these bytes: a
//   fingerprint samples a large file, so other bytes can share it; those are `fail` with
//   `ASSET_CHANGED` (terminal: a check of the same fingerprint would find the kept verdict, so the
//   asset must be probed again, `fin asset reprobe`), never the old pass;
// - `fail` with a failed check's code (`SVG_UNSAFE`, `SVG_INVALID`), starting nothing;
// - `checking` on a miss, after starting the server's own check of the file (`ensure`: the
//   system owner's job, as for a look), so the client asks again; a server with no media checks
//   cannot start one: `SVG_UNCHECKED {reason: workerUnavailable}`.
// `blake3` is always the current bytes': the client draws only bytes whose BLAKE3 is a pass's.
import { open } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { SvgChecks } from "./svg-check.ts";

/** The largest SVG read (the workers' `READ_LIMIT`, `fin-workers/src/media/svgs.rs`). */
export const SVG_READ_LIMIT = 256 * 1024 * 1024;

export interface SvgVerdictDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch" | "snapshot" | "dirOf">;
  /** `media.svgCheck`'s verdicts; absent: no check can start (`SVG_UNCHECKED`). */
  readonly checks?: Pick<SvgChecks, "verdict" | "ensure"> | undefined;
  /** The file's hash as read now (tests); default [`blake3File`]. */
  readonly hash?: (path: string) => Promise<string>;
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

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The BLAKE3 (hex) of the file at `path`, read whole: `MEDIA_LIMIT {limit: svgBytes}` past [`SVG_READ_LIMIT`]. */
export async function blake3File(path: string): Promise<string> {
  const f = await open(path, "r");
  try {
    const size = (await f.stat()).size;
    if (size > SVG_READ_LIMIT) throw finError("MEDIA_LIMIT", `the SVG is ${size} bytes, past ${SVG_READ_LIMIT}`, { limit: "svgBytes", value: size });
    const bytes = await f.readFile();
    const { blake3Hex } = await import("@finisher/fin-node");
    return blake3Hex(bytes);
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

export function svgVerdict(deps: SvgVerdictDeps, req: SvgVerdictRequest): Effect.Effect<SvgVerdictAnswer, FinError> {
  const hash = deps.hash ?? blake3File;
  return Effect.gen(function* () {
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
    const blake3 = yield* Effect.tryPromise({ try: () => hash(path), catch: (e) => unreadable(req.asset, e) });
    const checks = deps.checks;
    if (checks === undefined) {
      return yield* Effect.fail(finError("SVG_UNCHECKED", "the SVG could not be checked (workerUnavailable)", { fingerprint, reason: "workerUnavailable" }, "ask again when media workers are available (fin status)"));
    }
    const v = yield* Effect.promise(() => checks.verdict(fingerprint));
    if (v === undefined) {
      void checks.ensure(fingerprint, path);
      return { state: "checking", blake3 } as const;
    }
    if (!v.ok) return { state: "fail", blake3, code: v.error.code } as const;
    if (v.result.blake3 !== blake3) return { state: "fail", blake3, code: "ASSET_CHANGED" } as const;
    return { state: "pass", blake3, raster: { width: v.result.raster.width, height: v.result.raster.height } } as const;
  });
}
