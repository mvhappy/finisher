// Graphic asset bytes for the browser (6F plan Decision 17, review focus 4): `media.url {projectId,
// asset, branch?}` mints a capability URL for the original of an asset of kind `image`, `svg`,
// `lottieTemplate`, `lut` or `matte`, at most `MAX_ASSET_URL_BYTES`. The chain has checked
// `project.read` and, the rule resolving `projectId`, reach: a project out of the caller's reach
// is the chain's `PROJECT_NOT_FOUND`, as one that does not exist. Reach is checked here again
// (a direct caller), and within it an asset that is not there and one of any other kind (a video
// or audio original, a font) are one `NOT_FOUND`, byte for byte: video and audio reach the
// browser as proxies only, fonts through Task 5's own URLs.
//
// The bytes are staged as `media.thumbs` stages its inputs, checked against the model first: the
// stored path (relative to the project folder, or absolute) is opened once, links followed as
// fin-probe follows them, and without blocking (a FIFO never blocks); the handle's own stat says
// it is a regular, non-empty file, and its bytes are copied through that handle into a private
// `.tmp` file under `<server-data>/media/asset-urls/`. The copy is fingerprinted as fin-probe does
// (`fp1:` + BLAKE3 of the size, the mtime and the bytes, sampled past 192 KiB) with the handle's
// size and mtime, which (with its ctime, inode and device) must be unchanged after the copy. A
// file larger than the cap is fingerprinted in place (three samples) and, only when it is the
// model's file, refused `ASSET_TOO_LARGE {asset, max}` without a byte copied.
//
// Every refusal before the fingerprint matches is one `ASSET_CHANGED {asset}`: missing, not a
// regular file, empty, unreadable, changed during the copy, or another fingerprint. The reason
// goes to the server log only, so a caller who can commit `asset.add {path}` with any path
// learns nothing of a file it does not have (its size, its existence) from the answer.
// Containment is content, as for every original: a crafted path reaches only a file whose
// fingerprint it knows. So what is served is exactly what was checked, whatever the original
// does later. Nothing is parsed here (an SVG included: `finisherd` never parses one, spec §11.2).
//
// A staged file is named by its SHA-256 (the URL's file and its `ETag`), shared by every URL of
// the same bytes, and kept while a live token names it. A second URL for the same path and
// fingerprint while such a copy lives mints on it without reading the original again. The copy
// runs outside the lock and within `COPY_DEADLINE_MS` (past it: `SERVER_TIMEOUT`, retryable, and
// its `.tmp` is removed); only the sweep (staged files no live token names, and `.tmp` files no
// copy in flight owns), the rename and the mint run one at a time, so a stuck read (a stalled
// mount) holds up no other URL, and a sweep never removes a file being minted. The start sweeps
// too (no token outlives a run).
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
/** Opening the original: links followed (as fin-probe), never blocking on a FIFO. */
const ORIGINAL = constants.O_RDONLY | (constants.O_NONBLOCK ?? 0);
/** How long one copy may take before its URL is refused `SERVER_TIMEOUT`. */
export const COPY_DEADLINE_MS = 30_000;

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
  /** Tests lower the copy's deadline (`COPY_DEADLINE_MS`). */
  readonly copyDeadlineMs?: number;
  /** Where a refusal's reason goes (the answer never says it). */
  readonly log?: (message: string) => void;
  /** Opens an original (default `fs.open`; tests stall or count reads). */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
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
/** The one answer to every file that is not the one the model fingerprinted. */
const changed = (asset: string): FinError =>
  finError("ASSET_CHANGED", `asset ${asset}'s file is missing or changed since it was added`, { asset }, "relink the asset to its file, or probe it again (fin asset reprobe)");
const tooLarge = (asset: string, max: number): FinError => finError("ASSET_TOO_LARGE", `asset ${asset}'s file is larger than the browser is given`, { asset, max }, "use a smaller file for this asset");
const timedOut = (asset: string, waitedMs: number): FinError => finError("SERVER_TIMEOUT", `asset ${asset}'s file could not be read in time`, { asset, waitedMs }, "try again");
const ioError = (asset: string, e: unknown): FinError => finError("IO_ERROR", `asset ${asset}'s file could not be staged`, { asset, cause: (e as { code?: unknown }).code ?? "unknown" });

/** A refusal of the original, for the log: answered as `changed`. */
class Refused {
  readonly reason: string;
  constructor(reason: string) {
    this.reason = reason;
  }
}
/** `p`, a read of the original: any failure of it is a refusal. */
const original = <A>(p: Promise<A>): Promise<A> =>
  p.catch((e: unknown) => {
    if (e instanceof Refused) throw e;
    const code = (e as { code?: unknown }).code;
    throw new Refused(code === "ENOENT" || code === "ENOTDIR" ? "missing" : code === "EISDIR" || code === "ENXIO" ? "notAFile" : `unreadable (${String(code ?? "unknown")})`);
  });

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
    if (bytesRead !== len) throw new Refused("shrank");
    parts.push(b);
  }
  return `fp1:${blake3Hex(Buffer.concat(parts))}`;
}

type Ident = { size: bigint; mtimeNs: bigint; ctimeNs: bigint; ino: bigint; dev: bigint };
const sameFile = (a: Ident, b: Ident): boolean => a.size === b.size && a.mtimeNs === b.mtimeNs && a.ctimeNs === b.ctimeNs && a.ino === b.ino && a.dev === b.dev;
const exists = (path: string): Promise<boolean> => stat(path).then(() => true, () => false);

export function makeAssetUrls(deps: AssetUrlsDeps): AssetUrls {
  const max = deps.maxBytes ?? MAX_ASSET_URL_BYTES;
  const deadline = deps.copyDeadlineMs ?? COPY_DEADLINE_MS;
  const openOriginal = deps.openOriginal ?? open;
  const log = deps.log ?? (() => undefined);
  let chain: Promise<unknown> = Promise.resolve();
  /** Runs `f` after every earlier sweep and mint (never a copy). */
  const serial = <A>(f: () => Promise<A>): Promise<A> => {
    const run = chain.then(f);
    chain = run.catch(() => undefined);
    return run;
  };
  /** The `.tmp` names of the copies in flight: the sweep leaves them. */
  const inFlight = new Set<string>();
  /** The staged name of the bytes of `path` at `fingerprint` (`<path>\0<fingerprint>`). */
  const reuse = new Map<string, string>();

  const sweepNow = async (): Promise<void> => {
    const live = deps.tokens.liveFiles("asset");
    for (const [k, name] of reuse) if (!live.has(name)) reuse.delete(k);
    const names = await readdir(deps.stageDir).catch(() => [] as string[]);
    await Promise.all(names.filter((n) => !live.has(n) && !inFlight.has(n)).map((n) => rm(join(deps.stageDir, n), { force: true, recursive: true }).catch(() => undefined)));
  };

  /**
   * Copies the original at `path` into `tmp`, checked against `fingerprint`: the staged name
   * (the bytes' SHA-256), or a refusal. `tmp` is removed unless the name is answered.
   */
  const copy = async (asset: string, path: string, fingerprint: string, tmp: string): Promise<string | FinError> => {
    let fh: FileHandle | undefined;
    let keep = false;
    try {
      fh = await original(openOriginal(path, ORIGINAL));
      const src = fh;
      const before = await original(src.stat({ bigint: true }));
      if (!before.isFile()) throw new Refused("notAFile");
      // An empty file's fingerprint is its size and mtime alone: nothing a crafted path could not know.
      if (before.size === 0n) throw new Refused("empty");
      if (before.size > BigInt(max)) {
        // Too large only for the model's own file (sampled in place): else it says nothing of the file.
        if ((await original(fastFingerprintOf(src, before.size, before.mtimeNs))) !== fingerprint) throw new Refused("fingerprint");
        return tooLarge(asset, max);
      }
      await mkdir(deps.stageDir, { recursive: true, mode: 0o700 });
      const out = await open(tmp, "wx+", 0o600);
      const hash = createHash("sha256");
      try {
        const size = Number(before.size);
        const buf = Buffer.alloc(Math.min(CHUNK, size + 1));
        let at = 0;
        for (;;) {
          const { bytesRead } = await original(src.read(buf, 0, buf.length, at));
          if (bytesRead === 0) break;
          at += bytesRead;
          // A file that grew while it was copied is not the one checked.
          if (at > size) throw new Refused("grew");
          const chunk = buf.subarray(0, bytesRead);
          hash.update(chunk);
          await out.write(chunk, 0, bytesRead, at - bytesRead);
        }
        if (at !== size) throw new Refused("shrank");
        if (!sameFile(before, await original(src.stat({ bigint: true })))) throw new Refused("changedWhileCopied");
        // The fingerprint of exactly the bytes that will be served.
        if ((await fastFingerprintOf(out, before.size, before.mtimeNs)) !== fingerprint) throw new Refused("fingerprint");
      } finally {
        await out.close();
      }
      keep = true;
      return hash.digest("hex");
    } catch (e) {
      if (!(e instanceof Refused)) return ioError(asset, e);
      log(`media.url: asset ${asset} (${path}) refused: ${e.reason}`);
      return changed(asset);
    } finally {
      await fh?.close().catch(() => undefined);
      if (!keep) await rm(tmp, { force: true }).catch(() => undefined);
    }
  };

  /** A token on the staged `name`, under the lock. */
  const mint = (principal: Principal, fingerprint: string, name: string) => {
    const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "asset", fingerprint, file: name });
    // The file is the staged name: no path, no name the project chose.
    return { url: `/media/cap/${token}/${name}`, expiresAt };
  };

  /** The URL of `path`'s bytes at `fingerprint`: a live copy's, or a new copy's. */
  const stageAndMint = async (principal: Principal, asset: string, path: string, fingerprint: string): Promise<{ url: string; expiresAt: number } | FinError> => {
    const key = `${path}\0${fingerprint}`;
    const reused = await serial(async () => {
      const name = reuse.get(key);
      if (name === undefined || !deps.tokens.liveFiles("asset").has(name) || !(await exists(join(deps.stageDir, name)))) return undefined;
      return mint(principal, fingerprint, name);
    });
    if (reused !== undefined) return reused;
    const tmpName = `.${randomUUID()}.tmp`;
    const tmp = join(deps.stageDir, tmpName);
    inFlight.add(tmpName);
    const copied = copy(asset, path, fingerprint, tmp);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<"late">((resolve) => {
      timer = setTimeout(() => resolve("late"), deadline);
      timer.unref?.();
    });
    const first = await Promise.race([copied, late]);
    clearTimeout(timer);
    if (first === "late") {
      // The copy may never end (a stalled mount): its file goes now, and whatever it answers later is dropped.
      log(`media.url: asset ${asset} (${path}) refused: not read within ${deadline} ms`);
      inFlight.delete(tmpName);
      await rm(tmp, { force: true }).catch(() => undefined);
      void copied.then(() => rm(tmp, { force: true }).catch(() => undefined));
      return timedOut(asset, deadline);
    }
    if (typeof first !== "string") {
      inFlight.delete(tmpName);
      return first;
    }
    return serial(async () => {
      try {
        await sweepNow();
        const final = join(deps.stageDir, first);
        // The same bytes staged before: that file serves (it may be open for a stream).
        if (await exists(final)) await rm(tmp, { force: true });
        else await rename(tmp, final);
        reuse.set(key, first);
        return mint(principal, fingerprint, first);
      } catch (e) {
        await rm(tmp, { force: true }).catch(() => undefined);
        return ioError(asset, e);
      } finally {
        inFlight.delete(tmpName);
      }
    });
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
      const minted = yield* Effect.promise(() => stageAndMint(principal, req.asset, path, fingerprint));
      if (!("url" in minted)) return yield* Effect.fail(minted);
      return minted;
    });

  return {
    url,
    file: (name) => (STAGED.test(name) ? join(deps.stageDir, name) : undefined),
    sweep: () => serial(sweepNow),
  };
}
