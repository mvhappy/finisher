// Graphic asset bytes for the browser (6F plan Decision 17, review focus 4): `media.url {projectId,
// asset, branch?}` mints a capability URL for the original of an asset of kind `image`, `svg`,
// `lottieTemplate`, `lut` or `matte`, at most `MAX_ASSET_URL_BYTES`. The chain has checked
// `project.read` and reach over `projectId` (the rule resolves it); reach is checked here again,
// so a principal out of reach, an asset that is not there and one of any other kind (a video or
// audio original, a font) are one `NOT_FOUND`, byte for byte: video and audio reach the browser
// as proxies only, fonts through Task 5's own URLs.
//
// The bytes are staged as `media.thumbs` stages its inputs, checked against the model first:
// the stored path (relative to the project folder, or absolute) is opened once without following
// a link at its last component and without blocking (a FIFO never blocks), the handle's own stat
// says it is a regular, non-empty file of at most the cap (`ASSET_TOO_LARGE`, nothing read), and
// its bytes are copied through that handle into a private file under `<server-data>/media/
// asset-urls/`. The copy is then fingerprinted as fin-probe does (`fp1:` + BLAKE3 of the size,
// the mtime and the bytes, sampled past 192 KiB) with the handle's size and mtime, which must be
// unchanged after the copy; a fingerprint that is not the model's is `ASSET_CHANGED {reason:
// fingerprint}`, a link, a folder or a device `ASSET_CHANGED {reason: notAFile}` (containment is
// content, as for every original: a crafted path reaches only a file whose fingerprint it knows).
// So what is served is exactly what was checked, whatever the original does later. Nothing is
// parsed here (an SVG included: `finisherd` never parses one, spec §11.2).
//
// A staged file is named by its SHA-256 (the URL's file and its `ETag`), shared by every URL of
// the same bytes, and kept while a live token names it: every mint first removes the staged files
// no live token names (and any partial copy), and so does the start (no token outlives a run).
// Mints and sweeps run one at a time, so a sweep never removes a file being minted.
import { createHash, randomUUID } from "node:crypto";
import { constants } from "node:fs";
import { mkdir, open, readdir, rename, rm, stat, type FileHandle } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { Principal } from "../principal.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type AssetUrlService, type CapTokens, reaches } from "./cap-tokens.ts";

/** The asset kinds whose originals the browser may read (Decision 17). */
export const GRAPHIC_ASSET_KINDS: ReadonlySet<string> = new Set(["image", "svg", "lottieTemplate", "lut", "matte"]);
/** The largest original served. */
export const MAX_ASSET_URL_BYTES = 64 * 1024 * 1024;
/** A staged file's name: the SHA-256 of its bytes, in lower-case hex. */
const STAGED = /^[0-9a-f]{64}$/;
/** fin-probe's fast fingerprint: files under this are hashed whole, else 64 KiB at three places. */
const WHOLE_FILE_LIMIT = 192 * 1024;
const SAMPLE = 64 * 1024;
const CHUNK = 1024 * 1024;
/** Opening the original: no link at its last component, never blocking on a FIFO. */
const NO_FOLLOW = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

export interface AssetUrlRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
}

export interface AssetUrlsDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf">;
  readonly tokens: CapTokens;
  /** Where staged bytes live (`<server-data>/media/asset-urls`, made 0700). */
  readonly stageDir: string;
  /** Tests lower the cap (`MAX_ASSET_URL_BYTES`). */
  readonly maxBytes?: number;
}

export interface AssetUrls extends AssetUrlService {
  /** The path of the staged file `name` (a token's file), or `undefined` for any other name. */
  readonly file: (name: string) => string | undefined;
  /** Removes the staged files no live token names. */
  readonly sweep: () => Promise<void>;
}

interface AssetJson {
  readonly kind?: unknown;
  readonly path?: unknown;
  readonly fingerprint?: unknown;
}

/** The one answer to an asset out of reach, not there, or of a kind never served. */
const notFound = (): FinError => finError("NOT_FOUND", "no such graphic asset", {}, "ask for an image, SVG, Lottie template, LUT or matte asset of the project");
const changed = (asset: string, reason: "fingerprint" | "notAFile"): FinError =>
  finError("ASSET_CHANGED", `asset ${asset}'s file changed since it was added`, { asset, reason }, "probe the asset again (fin asset reprobe), or relink it");
const tooLarge = (asset: string, bytes: number, max: number): FinError =>
  finError("ASSET_TOO_LARGE", `asset ${asset}'s file is larger than the browser is given`, { asset, bytes, max }, "use a smaller file for this asset");
const missing = (asset: string): FinError => finError("FILE_NOT_FOUND", `asset ${asset}'s file is missing`, { asset }, "relink the asset to its file");
const ioError = (asset: string, e: unknown): FinError => finError("IO_ERROR", `asset ${asset}'s file could not be staged`, { asset, cause: (e as { code?: unknown }).code ?? "unknown" });

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/**
 * fin-probe's `fingerprint_reader` (`crates/fin-probe/src/lib.rs`) of `size` bytes read through
 * `fh`, with `mtimeNs`: `fp1:` + BLAKE3 of the size and mtime (little-endian `u64` and `i64`),
 * then the whole file under 192 KiB, else 64 KiB at its start, its middle and its end.
 */
export async function fastFingerprintOf(fh: FileHandle, size: bigint, mtimeNs: bigint): Promise<string> {
  const head = Buffer.alloc(16);
  head.writeBigUInt64LE(size, 0);
  head.writeBigInt64LE(mtimeNs, 8);
  const n = Number(size);
  const spans: Array<[number, number]> = n < WHOLE_FILE_LIMIT ? [[0, n]] : [0, Math.floor(n / 2) - SAMPLE / 2, n - SAMPLE].map((at) => [at, SAMPLE]);
  const parts: Buffer[] = [head];
  for (const [at, len] of spans) {
    const b = Buffer.alloc(len);
    const { bytesRead } = await fh.read(b, 0, len, at);
    if (bytesRead !== len) throw Object.assign(new Error("short read"), { code: "SHORT" });
    parts.push(b);
  }
  return `fp1:${blake3Hex(Buffer.concat(parts))}`;
}

const sameFile = (a: { size: bigint; mtimeNs: bigint; ino: bigint; dev: bigint }, b: typeof a): boolean => a.size === b.size && a.mtimeNs === b.mtimeNs && a.ino === b.ino && a.dev === b.dev;

export function makeAssetUrls(deps: AssetUrlsDeps): AssetUrls {
  const max = deps.maxBytes ?? MAX_ASSET_URL_BYTES;
  let chain: Promise<unknown> = Promise.resolve();
  /** Runs `f` after every earlier mint and sweep. */
  const serial = <A>(f: () => Promise<A>): Promise<A> => {
    const run = chain.then(f);
    chain = run.catch(() => undefined);
    return run;
  };

  const sweepNow = async (): Promise<void> => {
    const live = deps.tokens.liveFiles("asset");
    const names = await readdir(deps.stageDir).catch(() => [] as string[]);
    await Promise.all(names.filter((n) => !live.has(n)).map((n) => rm(join(deps.stageDir, n), { force: true, recursive: true }).catch(() => undefined)));
  };

  /** Copies the original at `path` into the stage, checked against `fingerprint`; the staged name. */
  const stage = async (asset: string, path: string, fingerprint: string): Promise<string | FinError> => {
    let fh: FileHandle;
    try {
      fh = await open(path, NO_FOLLOW);
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if (code === "ENOENT" || code === "ENOTDIR") return missing(asset);
      if (code === "ELOOP" || code === "EMLINK" || code === "ENXIO" || code === "EISDIR") return changed(asset, "notAFile");
      return ioError(asset, e);
    }
    let tmp: string | undefined;
    try {
      const before = await fh.stat({ bigint: true });
      if (!before.isFile()) return changed(asset, "notAFile");
      if (before.size > BigInt(max)) return tooLarge(asset, Number(before.size), max);
      // An empty file's fingerprint is its size and mtime alone: nothing a crafted path could not know.
      if (before.size === 0n) return changed(asset, "fingerprint");
      await mkdir(deps.stageDir, { recursive: true, mode: 0o700 });
      tmp = join(deps.stageDir, `.${randomUUID()}.tmp`);
      const out = await open(tmp, "wx+", 0o600);
      const hash = createHash("sha256");
      try {
        const size = Number(before.size);
        const buf = Buffer.alloc(Math.min(CHUNK, size + 1));
        let at = 0;
        for (;;) {
          const { bytesRead } = await fh.read(buf, 0, buf.length, at);
          if (bytesRead === 0) break;
          at += bytesRead;
          // A file that grew while it was copied is not the one checked.
          if (at > size) return changed(asset, "fingerprint");
          const chunk = buf.subarray(0, bytesRead);
          hash.update(chunk);
          await out.write(chunk, 0, bytesRead, at - bytesRead);
        }
        if (at !== size) return changed(asset, "fingerprint");
        const after = await fh.stat({ bigint: true });
        if (!sameFile(before, after)) return changed(asset, "fingerprint");
        // The fingerprint of exactly the bytes that will be served.
        if ((await fastFingerprintOf(out, before.size, before.mtimeNs)) !== fingerprint) return changed(asset, "fingerprint");
      } finally {
        await out.close();
      }
      const name = hash.digest("hex");
      const final = join(deps.stageDir, name);
      // The same bytes staged before: that file serves (it may be open for a stream).
      if (await stat(final).then(() => true, () => false)) await rm(tmp, { force: true });
      else await rename(tmp, final);
      tmp = undefined;
      return name;
    } catch (e) {
      return ioError(asset, e);
    } finally {
      await fh.close().catch(() => undefined);
      if (tmp !== undefined) await rm(tmp, { force: true }).catch(() => undefined);
    }
  };

  const url = (principal: Principal, req: AssetUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> =>
    Effect.gen(function* () {
      if (!reaches(principal, [req.projectId])) return yield* Effect.fail(notFound());
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const assets = isObj(snap.project) && isObj(snap.project.assets) ? snap.project.assets : {};
      const a = Object.hasOwn(assets, req.asset) ? (assets[req.asset] as AssetJson) : undefined;
      if (a === undefined || typeof a.kind !== "string" || !GRAPHIC_ASSET_KINDS.has(a.kind) || typeof a.path !== "string" || typeof a.fingerprint !== "string") return yield* Effect.fail(notFound());
      const dir = deps.registry.dirOf(req.projectId);
      const path = isAbsolute(a.path) || dir === undefined ? a.path : join(dir, a.path);
      const fingerprint = a.fingerprint;
      const minted = yield* Effect.promise(() =>
        serial(async (): Promise<{ readonly ok: true; readonly url: string; readonly expiresAt: number } | { readonly ok: false; readonly error: FinError }> => {
          await sweepNow();
          const name = await stage(req.asset, path, fingerprint);
          if (typeof name !== "string") return { ok: false, error: name };
          const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "asset", fingerprint, file: name });
          // The file is the staged name: no path, no name the project chose.
          return { ok: true, url: `/media/cap/${token}/${name}`, expiresAt };
        }),
      );
      if (!minted.ok) return yield* Effect.fail(minted.error);
      return { url: minted.url, expiresAt: minted.expiresAt };
    });

  return {
    url,
    file: (name) => (STAGED.test(name) ? join(deps.stageDir, name) : undefined),
    sweep: () => serial(sweepNow),
  };
}
