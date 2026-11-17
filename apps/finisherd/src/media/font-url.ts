// Pinned fonts for the browser (6F plan Decision 18): `fonts.url {projectId, sha256, branch?}`
// mints a capability URL for a font file the project pins on that branch (`main` by default),
// read from the server's font cache (`<server-data>/fonts/<sha256>`, fin-fonts' layout) by its
// name alone: no path comes from the client. The chain has checked `project.read` and, the rule
// resolving `projectId`, reach; reach is checked here again (a direct caller). A project out of
// reach, a name that is not a SHA-256, and a file the project does not pin are one `NOT_FOUND`,
// byte for byte (a cached file another project pins says nothing to this caller).
//
// A file the project pins but the cache does not hold, or holds with other bytes (or as a link,
// never followed), is `FONT_MISSING {key, sha256, reason: notCached | hashMismatch}`: the caller
// reads the project's pins anyway, so this tells it nothing new, and its fix is `fonts.fetch`.
// The file is hashed (SHA-256) through one no-follow handle before a token is minted, and again
// only when its identity (inode, size, mtime, ctime) changed since. Faces pinned from a font
// asset are served once their file is in the cache (the server reads asset files itself; the
// browser gets cache files only).
//
// The token is `{kind: font, sha256}` in the shared `CapTokens`: the same TTL, per-principal cap,
// stream caps and revocation as every capability URL; `media/http.ts` serves it from the same
// directory, by name, through a no-follow handle.
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { open } from "node:fs/promises";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { Principal } from "../principal.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type CapTokens, reaches } from "./cap-tokens.ts";

/** A font file's name in the cache: its SHA-256 in lowercase hex. */
const SHA256 = /^[0-9a-f]{64}$/;
/** fin-fonts' `MAX_FILE_SIZE`: a larger cache file is never read. */
export const MAX_FONT_FILE_BYTES = 64 * 1024 * 1024;
/** A cache file is opened without following a link, and never blocks (a FIFO). */
export const OPEN_FONT = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);
const CHUNK = 1024 * 1024;

export interface FontUrlRequest {
  readonly projectId: string;
  readonly sha256: string;
  readonly branch?: string | undefined;
}

export interface FontUrlService {
  readonly url: (principal: Principal, req: FontUrlRequest) => Effect.Effect<{ url: string; expiresAt: number }, FinError>;
}

export interface FontUrls extends FontUrlService {
  /** The cache path of the font file `sha256` (a token's), or `undefined` for any other name. */
  readonly file: (sha256: string) => string | undefined;
}

export interface FontUrlsDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch">;
  readonly tokens: CapTokens;
  /** The server's font cache (`<server-data>/fonts`). */
  readonly fontsDir: string;
  /** Where a refusal's reason goes. */
  readonly log?: (message: string) => void;
}

/** The one answer to a project out of reach, a malformed name and a file not pinned. */
const notFound = (): FinError => finError("NOT_FOUND", "no such font file", {}, "ask for a font file the project pins, by the sha256 its pin records");
const missing = (key: string, sha256: string, reason: "notCached" | "hashMismatch", projectId: string): FinError =>
  finError("FONT_MISSING", `font ${key} is not available on this server (${reason}); captions using it are unmeasured`, { key, sha256, reason }, `fetch it with fonts.fetch {pinned: "${projectId}"}, then ask again`);

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The key of a pin of `sha256` in the project JSON `project`, if it pins one. */
function pinKeyOf(project: unknown, sha256: string): string | undefined {
  const pins = isObj(project) && isObj(project.fonts) && isObj(project.fonts.pins) ? project.fonts.pins : {};
  return Object.keys(pins).find((k) => isObj(pins[k]) && pins[k].sha256 === sha256);
}

type Ident = string;

/**
 * The SHA-256 of the cache file at `path`, read whole through one no-follow handle (memoised by its
 * identity); `undefined` when it is missing, a link, not a regular file, or past `MAX_FONT_FILE_BYTES`.
 * The file is served later by name: a cache file replaced in between is caught by the client, which
 * checks every font's bytes against its SHA-256 (`FetchedFonts`).
 */
async function hashOf(path: string, known: Map<string, { ident: Ident; sha: string }>): Promise<string | undefined> {
  const fh = await open(path, OPEN_FONT).catch(() => undefined);
  if (fh === undefined) return undefined;
  try {
    const st = await fh.stat({ bigint: true });
    if (!st.isFile() || st.size > BigInt(MAX_FONT_FILE_BYTES)) return undefined;
    const ident = `${st.dev}:${st.ino}:${st.size}:${st.mtimeNs}:${st.ctimeNs}`;
    const seen = known.get(path);
    if (seen?.ident === ident) return seen.sha;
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
    await fh.close().catch(() => undefined);
  }
}

export function makeFontUrls(deps: FontUrlsDeps): FontUrls {
  const log = deps.log ?? (() => undefined);
  const file = (sha256: string) => (SHA256.test(sha256) ? join(deps.fontsDir, sha256) : undefined);
  /** The last hash of each cache file, by its identity. */
  const known = new Map<string, { ident: Ident; sha: string }>();
  const url = (principal: Principal, req: FontUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> =>
    Effect.gen(function* () {
      if (!reaches(principal, [req.projectId])) return yield* Effect.fail(notFound());
      const path = file(req.sha256);
      if (path === undefined) return yield* Effect.fail(notFound());
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const key = pinKeyOf(snap.project, req.sha256);
      if (key === undefined) return yield* Effect.fail(notFound());
      const got = yield* Effect.promise(() => hashOf(path, known).catch(() => undefined));
      if (got !== req.sha256) {
        const reason = got === undefined ? "notCached" : "hashMismatch";
        if (got !== undefined) log(`fonts.url: the cached font file ${req.sha256} hashes to ${got} (hashMismatch); not served`);
        return yield* Effect.fail(missing(key, req.sha256, reason, req.projectId));
      }
      const { token, expiresAt } = deps.tokens.mintFor(principal, { kind: "font", sha256: req.sha256 });
      return { url: `/media/cap/${token}/${req.sha256}`, expiresAt };
    });
  return { url, file };
}

/** `fonts.url` (the chain has checked `project.read`): `SERVER_UNAVAILABLE` where the server has no media wiring. */
export function fontsUrl(service: FontUrlService | undefined, principal: Principal, req: FontUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> {
  return service === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "font URLs are not served here", { feature: "fontUrls" })) : service.url(principal, req);
}
