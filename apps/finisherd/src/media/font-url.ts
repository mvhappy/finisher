// Pinned fonts for the browser (6F plan Decision 18): `fonts.url {projectId, sha256, branch?}`
// mints a capability URL for a font file the project pins on that branch (`main` by default),
// named by its SHA-256 alone: no path comes from the client. The chain has checked
// `project.read` and, the rule resolving `projectId`, reach: through the chain a project out of
// the caller's reach is the chain's `PROJECT_NOT_FOUND`, as one that does not exist. Reach is
// checked here again (a direct caller), and then a project out of reach, a name that is not a
// SHA-256, and a file the project does not pin are one `NOT_FOUND`, byte for byte (a cached file
// another project pins says nothing to this caller).
//
// The bytes come from where the native measurer reads them (`crates/fin-node/src/fonts/
// provider.rs`): the server's font cache (`<server-data>/fonts/<sha256>`, fin-fonts' layout)
// first, read through a no-follow handle (a link there is not the file); else, for a face pinned
// from a font asset (`source: {type: "asset"}`), the asset's own file, hash-checked and staged
// (`font-stage.ts`). The cache file is hashed (SHA-256) through one handle before a token is
// minted, and again only when its identity (device, inode, size, mtime, ctime) changed since;
// concurrent calls on the same changed file share one hash.
//
// A pinned file that cannot be served is `FONT_MISSING {key, sha256, reason}` with fin-node's
// reasons (the caller reads the project's pins anyway, so this tells it nothing new): a catalog
// pin the cache lacks is `notFetched`, one it holds with other bytes `hashMismatch`, and the fix
// is `fonts.fetch`; an asset pin whose asset or file is gone is `notFound`, one whose file holds
// other bytes `hashMismatch`, and the fix is to relink or re-add the asset (`fonts.fetch` never
// fetches an asset's face).
//
// The token is `{kind: font, sha256, from}` in the shared `CapTokens`: the same TTL, per-principal
// cap, stream caps and revocation as every capability URL; `media/http.ts` serves it by name from
// the cache or the stage (`from`), through a no-follow handle.
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { type FileHandle, open } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { Principal } from "../principal.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type CapTokens, reaches } from "./cap-tokens.ts";
import { type AssetReason, CHUNK, identOf, makeFontStage, MAX_FONT_FILE_BYTES } from "./font-stage.ts";
import { assetPath, type Roots, rootsOfProject } from "./roots.ts";
import type { OriginalFs } from "./original-fs.ts";

export { MAX_FONT_FILE_BYTES } from "./font-stage.ts";

/** A font file's name in the cache: its SHA-256 in lowercase hex. */
const SHA256 = /^[0-9a-f]{64}$/;
/** A cache file is opened without following a link, and never blocks (a FIFO). */
export const OPEN_FONT = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

export interface FontUrlRequest {
  readonly projectId: string;
  readonly sha256: string;
  readonly branch?: string | undefined;
}

export interface FontUrlService {
  readonly url: (principal: Principal, req: FontUrlRequest) => Effect.Effect<{ url: string; expiresAt: number }, FinError>;
}

/** Where a font token's file is: the font cache, or the stage of font asset files. */
export type FontFrom = "cache" | "stage";

export interface FontUrls extends FontUrlService {
  /** The path of the font file `sha256` (a token's) in `from`, or `undefined` for any other name. */
  readonly file: (sha256: string, from: FontFrom) => string | undefined;
  /** Removes the staged font asset files no live token names. */
  readonly sweep: () => Promise<void>;
}

export interface FontUrlsDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf" | "rootsOf">;
  readonly tokens: CapTokens;
  /** The server's font cache (`<server-data>/fonts`). */
  readonly fontsDir: string;
  /** Where font asset files are staged (`<server-data>/media/font-urls`, made 0700). */
  readonly stageDir: string;
  /** Tests lower the copy's deadline (`FONT_COPY_DEADLINE_MS`). */
  readonly copyDeadlineMs?: number;
  /** Opens a font asset's file (default `fs.open`; tests stall or count opens). */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
  /** The limiter for originals (#218; tests: their own); default the process's. */
  readonly originals?: OriginalFs;
  /** Where a refusal's reason goes. */
  readonly log?: (message: string) => void;
}

/** The one answer to a project out of reach, a malformed name and a file not pinned. */
const notFound = (): FinError => finError("NOT_FOUND", "no such font file", {}, "ask for a font file the project pins, by the sha256 its pin records");
const unmeasured = (key: string, reason: string) => `font ${key} is not available on this server (${reason}); captions using it are unmeasured`;
/** A catalog pin the cache lacks (`notFetched`) or holds with other bytes. */
const notFetched = (key: string, sha256: string, reason: "notFetched" | "hashMismatch", projectId: string): FinError =>
  finError("FONT_MISSING", unmeasured(key, reason), { key, sha256, reason }, `fetch it with fonts.fetch {pinned: "${projectId}"}, then ask again`);
/** An asset pin whose asset or file is gone (`notFound`), or whose file holds other bytes. */
const assetMissing = (key: string, sha256: string, reason: AssetReason, asset: string): FinError =>
  finError("FONT_MISSING", unmeasured(key, reason), { key, sha256, reason }, `relink font asset ${asset} to its file as it was imported, or add the font again (fin asset add) and fin fonts repin ${key}; then ask again`);
const timedOut = (key: string, waitedMs: number): FinError => finError("SERVER_TIMEOUT", `font ${key}'s asset file could not be read in time`, { key, waitedMs }, "try again");
const ioError = (key: string, cause: string): FinError => finError("IO_ERROR", `font ${key}'s asset file could not be staged`, { key, cause });

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** A pin of the file: its key, and the asset it was pinned from (an asset pin). */
interface PinOf {
  readonly key: string;
  readonly asset?: string;
}

/** The pins of `sha256` in the project JSON `project`, by key. */
function pinsOf(project: unknown, sha256: string): PinOf[] {
  const pins = isObj(project) && isObj(project.fonts) && isObj(project.fonts.pins) ? project.fonts.pins : {};
  return Object.keys(pins)
    .sort()
    .flatMap((key) => {
      const p = pins[key];
      if (!isObj(p) || p.sha256 !== sha256) return [];
      const source = isObj(p.source) ? p.source : {};
      return [source.type === "asset" && typeof source.asset === "string" ? { key, asset: source.asset } : { key }];
    });
}

/** The file of `asset` in the project JSON `project`, its location resolved under `roots` as natively (arch D40); `undefined` when there is none. */
function assetFileOf(project: unknown, asset: string, roots: Roots | undefined): string | undefined {
  const assets = isObj(project) && isObj(project.assets) ? project.assets : {};
  return assetPath(Object.hasOwn(assets, asset) ? assets[asset] : undefined, roots);
}

export function makeFontUrls(deps: FontUrlsDeps): FontUrls {
  const log = deps.log ?? (() => undefined);
  const name = (sha256: string) => (SHA256.test(sha256) ? sha256 : undefined);
  const stage = makeFontStage({
    tokens: deps.tokens,
    stageDir: deps.stageDir,
    log,
    ...(deps.copyDeadlineMs === undefined ? {} : { copyDeadlineMs: deps.copyDeadlineMs }),
    ...(deps.openOriginal === undefined ? {} : { openOriginal: deps.openOriginal }),
    ...(deps.originals === undefined ? {} : { originals: deps.originals }),
  });
  /** The last hash of each cache file, by its identity. */
  const known = new Map<string, { ident: string; sha: string }>();
  /** The hashes in flight, by `<path>\0<identity>`: concurrent calls share one. */
  const hashing = new Map<string, Promise<string | undefined>>();

  /**
   * The SHA-256 of the cache file at `path`, read whole through one no-follow handle; `undefined`
   * when it is missing, a link, not a regular file, or past `MAX_FONT_FILE_BYTES`. The file is
   * served later by name: a cache file replaced in between is caught by the client, which checks
   * every font's bytes against its SHA-256 (`FetchedFonts`).
   */
  const hashOf = async (path: string): Promise<string | undefined> => {
    const fh = await open(path, OPEN_FONT).catch(() => undefined);
    if (fh === undefined) return undefined;
    let owned = false;
    try {
      const st = await fh.stat({ bigint: true });
      if (!st.isFile() || st.size > BigInt(MAX_FONT_FILE_BYTES)) return undefined;
      const ident = identOf(st);
      const seen = known.get(path);
      if (seen?.ident === ident) return seen.sha;
      const key = `${path}\0${ident}`;
      const running = hashing.get(key);
      if (running !== undefined) return await running;
      owned = true;
      const run = (async () => {
        try {
          const hash = createHash("sha256");
          const buf = Buffer.alloc(CHUNK);
          for (let at = 0; ; ) {
            const { bytesRead } = await fh.read(buf, 0, CHUNK, at);
            if (bytesRead === 0) break;
            hash.update(buf.subarray(0, bytesRead));
            at += bytesRead;
          }
          const sha = hash.digest("hex");
          known.set(path, { ident, sha });
          return sha;
        } finally {
          hashing.delete(key);
          await fh.close().catch(() => undefined);
        }
      })();
      hashing.set(key, run);
      return await run;
    } finally {
      if (!owned) await fh.close().catch(() => undefined);
    }
  };

  const url = (principal: Principal, req: FontUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> =>
    Effect.gen(function* () {
      if (!reaches(principal, [req.projectId])) return yield* Effect.fail(notFound());
      const sha256 = name(req.sha256);
      if (sha256 === undefined) return yield* Effect.fail(notFound());
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const pins = pinsOf(snap.project, sha256);
      if (pins.length === 0) return yield* Effect.fail(notFound());
      // The cache first, as the native measurer reads it.
      const cached = yield* Effect.promise(() => hashOf(join(deps.fontsDir, sha256)).catch(() => undefined));
      if (cached === sha256) {
        const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "font", sha256, from: "cache" });
        return { url: `/media/cap/${token}/${sha256}`, expiresAt };
      }
      if (cached !== undefined) log(`fonts.url: the cached font file ${sha256} hashes to ${cached} (hashMismatch); not served`);
      const fromAssets = pins.filter((p): p is Required<PinOf> => p.asset !== undefined);
      if (fromAssets.length === 0) return yield* Effect.fail(notFetched(pins[0]!.key, sha256, cached === undefined ? "notFetched" : "hashMismatch", req.projectId));
      // Then the file of each asset the face was pinned from: the first refusal is the answer.
      const roots = rootsOfProject(deps.registry, req.projectId);
      let refused: { pin: Required<PinOf>; reason: AssetReason } | undefined;
      for (const pin of fromAssets) {
        const path = assetFileOf(snap.project, pin.asset, roots);
        if (path === undefined) {
          log(`fonts.url: font ${pin.key}'s asset ${pin.asset} has no file in project ${req.projectId}: notFound`);
          refused ??= { pin, reason: "notFound" };
          continue;
        }
        const got = yield* Effect.promise(() => stage.stageAndMint(principal, path, sha256));
        if ("url" in got) return got;
        if ("failed" in got) return yield* Effect.fail(got.failed === "timeout" ? timedOut(pin.key, got.waitedMs) : ioError(pin.key, got.cause));
        refused ??= { pin, reason: got.refused };
      }
      return yield* Effect.fail(assetMissing(refused!.pin.key, sha256, refused!.reason, refused!.pin.asset));
    });

  return {
    url,
    file: (sha256, from) => (name(sha256) === undefined ? undefined : from === "cache" ? join(deps.fontsDir, sha256) : stage.file(sha256)),
    sweep: stage.sweep,
  };
}

/** `fonts.url` (the chain has checked `project.read`): `SERVER_UNAVAILABLE` where the server has no media wiring. */
export function fontsUrl(service: FontUrlService | undefined, principal: Principal, req: FontUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> {
  return service === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "font URLs are not served here", { feature: "fontUrls" })) : service.url(principal, req);
}
