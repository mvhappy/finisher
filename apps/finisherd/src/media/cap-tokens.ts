// Capability URLs for media bytes (6B-1 plan Decisions 13 and 14; spec 6 §7.3). `media.url
// {key, file}` is the one way to a URL: it needs `project.read` (the chain's) and reach over one
// of the projects the entry serves (`MediaCache.projectsOf`), and a key the caller cannot reach
// is `NOT_FOUND`, the answer for a key that is not there. The token is 32 random bytes in
// base64url, held in memory only (looked up by its SHA-256, like a ticket; the token itself is
// kept beside it so `media.url` can answer a live one again), bound to `{key, file, principal}`
// and live for `CAP_TTL_MS`; `media.url` is idempotent per target and principal (`urlFor`). A
// principal holds `MAX_CAP_TOKENS_PER_PRINCIPAL` at once (a newer one drops its oldest), and a
// preview frame's single-use token is in a budget of its own (`MAX_FRAME_TOKENS_PER_PRINCIPAL`),
// and so is a `project.list` poster's (`MAX_POSTER_TOKENS_PER_PRINCIPAL`, #1148).
// A principal loses them all when it is revoked (`Tickets.onDrop`, the one revoke path): its
// streams in flight are cut then too, as a revoked connection's are. A principal reads at most
// `MAX_MEDIA_STREAMS_PER_PRINCIPAL` streams at once. The URL is origin-relative: the client
// resolves it against the HTTP origin it reached the server on (the loopback listener, or the
// remote one over TLS).
// 6F: a token names one target of a kind (`CapTarget`), each kind served by its own source in
// `http.ts`: `entry` (a cache entry's file, above) and `asset` (Decision 17: a graphic asset's
// staged bytes, `asset-url.ts`; `media.url {projectId, asset, branch?}`) and `font` (Task 5,
// Decision 18: a pinned font file by SHA-256, from the server's font cache or, pinned from a font
// asset, its staged copy, `font-url.ts`; `fonts.url {projectId, sha256, branch?}`).
import { createHash, randomBytes } from "node:crypto";
import type { FinError } from "@finisher/contracts";
import { Context, Effect } from "effect";
import { attempt, finError } from "../errors.ts";
import type { Principal } from "../principal.ts";
import { principalKeyOf } from "../auth/tickets.ts";
import type { MediaCacheService } from "./cache.ts";

/** How long a capability URL lives, at most (spec §7.3). */
export const CAP_TTL_MS = 10 * 60_000;
/** Live tokens one principal holds: a newer one drops its oldest. */
export const MAX_CAP_TOKENS_PER_PRINCIPAL = 64;
/**
 * Server-rendered preview frames (6F Task 24, #810; spec 6 §7.3): the client mints a URL for each
 * frame it shows, up to 30 or 60 a second, which would turn the 64 over in a second or two and
 * break the URLs handed to elements (an `<img>` has no re-mint). A frame's token (an entry of the
 * `preview` recipe, a `.webp` file) is in a budget of its own: 120 a principal, two seconds of
 * frames at 60 fps (the client mints one only as it shows a frame, holding at most 16 ahead).
 */
export const MAX_FRAME_TOKENS_PER_PRINCIPAL = 120;
/**
 * A frame token lives 10 s and serves one `GET` (a `HEAD` does not spend it). The client
 * (`CapUrls`) takes a stream slot before it mints, so the read follows the mint at once; 10 s
 * covers a slow `media.url` answer and connection on a loaded host, and a URL that leaks is spent
 * or dead within seconds.
 */
export const FRAME_TOKEN_TTL_MS = 10_000;
/**
 * `project.list` hands out one URL per project with a poster (#1148), every time the home screen
 * lists: from the 64 they would push out the media URLs the caller holds. A poster's token is an
 * ordinary one (reusable, `CAP_TTL_MS`) in a budget of its own; one list gives no more posters
 * than half of it (`postersAList`), so every URL it answers is live and none it answered before
 * is pushed out while it still works.
 */
export const MAX_POSTER_TOKENS_PER_PRINCIPAL = 256;
/** The recipe of server-rendered preview frames (`fin-media` `jobs::preview_frames::PREVIEW`; a test holds them equal). */
export const PREVIEW_RECIPE = "preview";
/** A token is 32 random bytes in base64url. */
export const CAP_TOKEN_BYTES = 32;
/** Streams one principal reads at once, every listener together (a further one is refused 503). */
export const MAX_MEDIA_STREAMS_PER_PRINCIPAL = 8;
const TOKEN_SHAPE = /^[A-Za-z0-9_-]{43}$/;

/** What a token serves, by kind. */
export type CapTarget =
  | { readonly kind: "entry"; readonly key: string; readonly file: string }
  | { readonly kind: "asset"; readonly fingerprint: string; readonly file: string }
  | { readonly kind: "font"; readonly sha256: string; readonly from: "cache" | "stage" };

export type CapGrant = CapTarget & {
  readonly principal: Principal;
  readonly expiresAt: number;
  /** A frame token (`MAX_FRAME_TOKENS_PER_PRINCIPAL`): spent by its first `GET`. */
  readonly single?: true;
};

/** Which budget a token is minted in (neither: the principal's ordinary one). */
export interface MintOptions {
  /** A preview frame's token: its own budget and life, single-use. */
  readonly frame?: boolean;
  /** A `project.list` poster's token: its own budget, otherwise an ordinary token. */
  readonly poster?: boolean;
}

type Pool = "media" | "frame" | "poster";
const poolOf = (o: MintOptions): Pool => (o.frame === true ? "frame" : o.poster === true ? "poster" : "media");

/** The file name a target's URL ends in (`/media/cap/<token>/<file>`). */
export function capFileOf(t: CapTarget): string {
  return t.kind === "font" ? t.sha256 : t.file;
}

type Held = CapGrant & {
  readonly owner: string;
  readonly pool: Pool;
  /** The token itself, kept beside its digest (in memory only) so `urlFor` can answer it again. */
  readonly token: string;
  readonly ttl: number;
};

/** One string per target, by kind: two targets are the same when their keys are. */
const TARGET_KEY: { readonly [K in CapTarget["kind"]]: (t: Extract<CapTarget, { kind: K }>) => string } = {
  entry: (t) => `entry\0${t.key}\0${t.file}`,
  asset: (t) => `asset\0${t.fingerprint}\0${t.file}`,
  font: (t) => `font\0${t.sha256}\0${t.from}`,
};
const targetKey = (t: CapTarget): string => (TARGET_KEY[t.kind] as (t: CapTarget) => string)(t);

const digest = (token: string): string => createHash("sha256").update(token, "utf8").digest("base64url");

export interface CapTokensOptions {
  readonly now?: () => number;
  readonly ttlMs?: number;
  readonly max?: number;
  readonly maxStreams?: number;
  readonly maxFrames?: number;
  readonly maxPosters?: number;
  readonly frameTtlMs?: number;
}

interface Stream {
  readonly principal: Principal;
  readonly cut: () => void;
}

export class CapTokens {
  readonly #live = new Map<string, Held>();
  readonly #now: () => number;
  readonly #ttl: number;
  readonly #max: number;
  readonly #maxStreams: number;
  readonly #maxFrames: number;
  readonly #maxPosters: number;
  readonly #frameTtl: number;
  /** Streams being served, by principal key. */
  readonly #streams = new Map<string, Set<Stream>>();

  constructor(options: CapTokensOptions = {}) {
    this.#now = options.now ?? Date.now;
    this.#ttl = Math.min(options.ttlMs ?? CAP_TTL_MS, CAP_TTL_MS);
    this.#max = options.max ?? MAX_CAP_TOKENS_PER_PRINCIPAL;
    this.#maxStreams = options.maxStreams ?? MAX_MEDIA_STREAMS_PER_PRINCIPAL;
    this.#maxFrames = options.maxFrames ?? MAX_FRAME_TOKENS_PER_PRINCIPAL;
    this.#maxPosters = options.maxPosters ?? MAX_POSTER_TOKENS_PER_PRINCIPAL;
    this.#frameTtl = options.frameTtlMs ?? FRAME_TOKEN_TTL_MS;
  }

  /** A token for `file` of the entry `key`, for `principal`. Reach is the caller's to have checked. */
  mint(principal: Principal, key: string, file: string): { token: string; expiresAt: number } {
    return this.mintFor(principal, { kind: "entry", key, file });
  }

  /**
   * A new token for `target`, for `principal`, in its budget (`o.frame`: the frames',
   * `o.poster`: the posters'). Reach is the caller's to have checked.
   */
  mintFor(principal: Principal, target: CapTarget, o: MintOptions = {}): { token: string; expiresAt: number } {
    const now = this.#now();
    this.#sweep(now);
    const owner = principalKeyOf(principal);
    const pool = poolOf(o);
    const frame = pool === "frame";
    const max = frame ? this.#maxFrames : pool === "poster" ? this.#maxPosters : this.#max;
    // The principal's own oldest of the same budget first (the map keeps insertion order).
    const own = [...this.#live].filter(([, g]) => g.owner === owner && g.pool === pool);
    for (const [d] of own.slice(0, Math.max(0, own.length - max + 1))) this.#live.delete(d);
    const token = randomBytes(CAP_TOKEN_BYTES).toString("base64url");
    const ttl = frame ? Math.min(this.#frameTtl, this.#ttl) : this.#ttl;
    const expiresAt = now + ttl;
    this.#live.set(digest(token), { ...target, principal, expiresAt, owner, pool, token, ttl, ...(frame ? { single: true as const } : {}) });
    return { token, expiresAt };
  }

  /**
   * `media.url`'s token for `target` and `principal` (and `project.list`'s, for a poster, from
   * the posters' budget). An ordinary one is the live one of its budget again while
   * more than half its life is left, else a new one: a client that renews before the end
   * (`CapUrls`, a minute before) gets a fresh one, and the old one serves until it expires. A frame
   * token is always new: the client never reads a frame's URL twice, and every loopback client
   * shares one principal, so two panes reading one frame would share a single-use token (one 404
   * and a re-mint).
   */
  urlFor(principal: Principal, target: CapTarget, o: MintOptions = {}): { token: string; expiresAt: number } {
    if (o.frame === true) return this.mintFor(principal, target, o);
    const now = this.#now();
    this.#sweep(now);
    const owner = principalKeyOf(principal);
    const key = targetKey(target);
    const pool = poolOf(o);
    for (const g of this.#live.values()) {
      if (g.owner !== owner || g.pool !== pool || targetKey(g) !== key) continue;
      if (g.expiresAt - now > g.ttl / 2) return { token: g.token, expiresAt: g.expiresAt };
    }
    return this.mintFor(principal, target, o);
  }

  /** Spends a single-use token (its first `GET` is being served); any other is untouched. */
  spend(token: string): void {
    if (!TOKEN_SHAPE.test(token)) return;
    const d = digest(token);
    if (this.#live.get(d)?.single === true) this.#live.delete(d);
  }

  /** The grant of a live token; `undefined` for an unknown, malformed, expired or dropped one. */
  resolve(token: string): CapGrant | undefined {
    if (!TOKEN_SHAPE.test(token)) return undefined;
    const d = digest(token);
    const held = this.#live.get(d);
    if (held === undefined) return undefined;
    if (held.expiresAt <= this.#now()) {
      this.#live.delete(d);
      return undefined;
    }
    const { token: _token, pool: _pool, ...grant } = held;
    return grant;
  }

  /**
   * Holds a stream of `grant`'s principal, cut by `cut` if the principal is revoked; the release,
   * or `undefined` when the principal already reads its `maxStreams`.
   */
  stream(grant: CapGrant, cut: () => void): (() => void) | undefined {
    const owner = principalKeyOf(grant.principal);
    const held = this.#streams.get(owner) ?? new Set<Stream>();
    if (held.size >= this.#maxStreams) return undefined;
    const s: Stream = { principal: grant.principal, cut };
    held.add(s);
    this.#streams.set(owner, held);
    return () => {
      held.delete(s);
      if (held.size === 0 && this.#streams.get(owner) === held) this.#streams.delete(owner);
    };
  }

  /** Drops the tokens of the principals `pred` selects (a credential revoked) and cuts their streams; how many tokens. */
  dropWhere(pred: (p: Principal) => boolean): number {
    let n = 0;
    for (const [d, g] of this.#live) {
      if (!pred(g.principal)) continue;
      this.#live.delete(d);
      n++;
    }
    for (const held of [...this.#streams.values()]) {
      for (const s of [...held]) if (pred(s.principal)) s.cut();
    }
    return n;
  }

  /** Streams being served (all principals). */
  get streams(): number {
    let n = 0;
    for (const held of this.#streams.values()) n += held.size;
    return n;
  }

  /** The files the live tokens of `kind` name (expired ones swept first). */
  liveFiles(kind: CapTarget["kind"]): Set<string> {
    this.#sweep(this.#now());
    const out = new Set<string>();
    for (const g of this.#live.values()) if (g.kind === kind) out.add(capFileOf(g));
    return out;
  }

  #sweep(now: number): void {
    for (const [d, g] of this.#live) if (g.expiresAt <= now) this.#live.delete(d);
  }

  get size(): number {
    return this.#live.size;
  }

  /**
   * How many posters one `project.list` answers: half the poster tokens a principal holds at
   * once. A URL is answered again while more than half its life is left and minted anew after
   * (`urlFor`), so a list's URLs and those of the list before it are live together, and the
   * ones before those have expired: listing again pushes out no URL that still works while the
   * posters are the same ones. A poster drawn anew between lists has a new URL beside its old
   * one, and with a full share of posters that can push out the oldest live URL before its time.
   */
  get postersAList(): number {
    return Math.floor(this.#maxPosters / 2);
  }
}

export class CapTokensTag extends Context.Service<CapTokensTag, CapTokens>()("finisherd/CapTokens") {}

/** The one answer to a key the caller cannot reach and to a key or file that is not there. */
const notFound = (): FinError => finError("NOT_FOUND", "no such media file", {}, "ask for a file an entry lists, by the key a media job gave");

/** Whether `p` reaches an entry serving `projects`: every project (`"*"`), or one of them. */
export function reaches(p: Principal, projects: ReadonlyArray<string>): boolean {
  if (p.projects === "*") return true;
  const mine = p.projects;
  return projects.some((id) => mine.includes(id));
}

/** `media.url`'s asset form (`asset-url.ts`, 6F Decision 17). */
export interface AssetUrlService {
  readonly url: (principal: Principal, req: { readonly projectId: string; readonly asset: string; readonly branch?: string | undefined }) => Effect.Effect<{ url: string; expiresAt: number }, FinError>;
}

export interface MediaUrlDeps {
  readonly cache: MediaCacheService;
  readonly tokens: CapTokens;
  /** The asset form's service (absent where the server has no media wiring: `SERVER_UNAVAILABLE`). */
  readonly assets?: AssetUrlService | undefined;
}

export type MediaUrlRequest = { readonly key: string; readonly file: string } | { readonly projectId: string; readonly asset: string; readonly branch?: string | undefined };

/**
 * `media.url`: a capability URL for `file` of the entry `key` (the chain has checked `project.read`).
 * A key outside the caller's reach, a key that is not there and a file the entry does not list
 * are one `NOT_FOUND`; a cache that did not open is its `CACHE_IO`.
 */
export function mediaUrl(deps: MediaUrlDeps, principal: Principal, req: MediaUrlRequest): Effect.Effect<{ url: string; expiresAt: number }, FinError> {
  if ("asset" in req) {
    return deps.assets === undefined ? Effect.fail(finError("SERVER_UNAVAILABLE", "graphic asset URLs are not served here", { feature: "assetUrls" })) : deps.assets.url(principal, req);
  }
  return Effect.gen(function* () {
    const cache = deps.cache.cache;
    // The unavailable service's `status` fails with the `CACHE_IO` of its open.
    if (cache === undefined) return yield* Effect.flatMap(deps.cache.status(), () => Effect.fail(notFound()));
    const meta = yield* attempt(() => cache.lookup(req.key));
    if (meta === null || !meta.files.some((f) => f.name === req.file)) return yield* Effect.fail(notFound());
    const projects = yield* attempt(() => cache.projectsOf(req.key));
    if (!reaches(principal, projects)) return yield* Effect.fail(notFound());
    // A preview frame (the `preview` recipe's WebP, read once by script) gets a frame token.
    const frame = meta.recipe === PREVIEW_RECIPE && req.file.endsWith(".webp");
    const { token, expiresAt } = deps.tokens.urlFor(principal, { kind: "entry", key: req.key, file: req.file }, { frame });
    return { url: `/media/cap/${token}/${encodeURIComponent(req.file)}`, expiresAt };
  });
}
