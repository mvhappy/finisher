// 6F Task 5 (plan Decision 18): `fonts.url {projectId, sha256, branch?}` mints a capability URL for
// a font file the project pins, read from the server's font cache (`<server-data>/fonts/<sha256>`)
// by its name alone (no path from the client), checked against its SHA-256 and served through
// `/media/cap/<token>/<sha256>` like every other capability URL: the same TTL, per-principal cap,
// stream caps and revocation. A file not pinned by the project, a project out of reach and a name
// that is not there are one `NOT_FOUND`. A face pinned from a font asset is served from the asset's
// own file (as the native measurer reads it), hash-checked and staged; a missing or changed file is
// `FONT_MISSING` with fin-node's reasons (`notFound`, `hashMismatch`) and a fix that relinks it.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { open, type FileHandle } from "node:fs/promises";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import { FinRpcs, requiredScopes, ruleOf } from "@finisher/contracts";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { revokeCredential } from "../src/auth/revoke.ts";
import { Tickets } from "../src/auth/tickets.ts";
import { ConnectionRegistry } from "../src/connections.ts";
import { toFinError } from "../src/errors.ts";
import { loopbackPolicy } from "../src/http/policy.ts";
import { CAP_TTL_MS, CapTokens, MAX_CAP_TOKENS_PER_PRINCIPAL } from "../src/media/cap-tokens.ts";
import { fontsUrl, makeFontUrls, type FontUrls } from "../src/media/font-url.ts";
import { makeMediaHttp } from "../src/media/http.ts";
import { LOCAL } from "../src/principal.ts";
import { makeTicketedWebSocketServer } from "../src/upgrade.ts";
import { fastFingerprint } from "./support/media.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { handlesLeft, watchHandleLeaks } from "./support/handle-leaks.ts";
import { OriginalFs } from "../src/media/original-fs.ts";

const agentOf = (id: string, projects: Principal["projects"]): Principal => ({ kind: "agent", id, scopes: ["project.read"], projects, branches: "*", human: false });
const NOBODY = agentOf("01agentnoneeeeeeeeeeeeeeee", []);

let tmp: string;
let serverData: string;
const engines: Engine[] = [];
const scopes: Scope.Closeable[] = [];

watchHandleLeaks();

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-font-url-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const e of engines.splice(0)) await e.close();
  const left = await handlesLeft(tmp);
  rmSync(tmp, { recursive: true, force: true });
  expect(left, "FileHandles the test's copies did not close").toEqual({ closedByGc: [], leftOpen: [] });
});

const sha = (b: Buffer) => createHash("sha256").update(b).digest("hex");
/** `n` bytes whose value at `i` is `(i * 7 + seed) % 251`: a font file, as far as the server cares (it never parses one). */
const bytes = (n: number, seed: number): Buffer => {
  const b = Buffer.alloc(n);
  for (let i = 0; i < n; i++) b[i] = (i * 7 + seed) % 251;
  return b;
};

/** Pinned by the project (on `main`), cached. */
const PINNED = bytes(70_000, 1);
/** Pinned only on the branch `alt`, cached. */
const ON_ALT = bytes(3000, 2);
/** In the cache, pinned by no project. */
const UNPINNED = bytes(5000, 3);
/** Pinned, not in the cache. */
const NOT_CACHED = bytes(4000, 4);
/** Pinned from a font asset (`fonts/imported.ttf` in the project folder), never in the cache. */
const FROM_ASSET = bytes(6000, 5);
const ASSET_KEY = "Imported|400|normal";

const tx = (txId: string, branch: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch, baseRev, schemaVersion: SCHEMA_VERSION, ops });
const pin = (family: string, file: Buffer) => ({
  op: "font.pin",
  key: `${family}|400|normal`,
  pin: { family, weight: 400, italic: false, face: 0, sha256: sha(file), size: file.length, format: "ttf", scripts: ["Latn"], source: { type: "catalog", entry: family.toLowerCase(), style: "regular", catalog: "2026.11.1" } },
});

/** Adds `FROM_ASSET` as a font asset (`$f`) and pins its face from it. */
const assetOps = (path: string) => [
  { op: "asset.add", id: "$f", location: { root: { kind: "project" }, path: "fonts/imported.ttf" }, fingerprint: fastFingerprint(path), kind: "font", font: { sha256: sha(FROM_ASSET), size: FROM_ASSET.length, format: "ttf", faces: [{ family: "Imported", index: 0, italic: false, scripts: ["Latn"], weight: 400 }] } },
  { op: "font.pin", key: ASSET_KEY, pin: { family: "Imported", weight: 400, italic: false, face: 0, sha256: sha(FROM_ASSET), size: FROM_ASSET.length, format: "ttf", scripts: ["Latn"], source: { type: "asset", asset: "$f" } } },
];

interface RigOptions {
  readonly copyDeadlineMs?: number;
  /** Opens a font asset's file (default `fs.open`): tests hang or count reads. */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
}

interface Rig {
  readonly pid: string;
  /** The font asset's file. */
  readonly assetFile: string;
  /** Where font asset files are staged. */
  readonly stage: string;
  readonly tokens: CapTokens;
  readonly clock: { now: number };
  readonly urls: FontUrls;
  readonly fontsDir: string;
  readonly logs: string[];
  readonly url: (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }) => Promise<{ url: string; expiresAt: number }>;
  readonly fail: (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }) => Promise<FinError>;
  readonly get: (path: string, headers?: Record<string, string>, method?: string) => Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>;
}

async function rig(options: RigOptions = {}): Promise<Rig> {
  const dir = join(tmp, "proj");
  const engine = await Engine.create(serverData, dir, "Fonts", "30");
  engines.push(engine);
  const assetFile = join(dir, "fonts", "imported.ttf");
  mkdirSync(join(dir, "fonts"), { recursive: true });
  writeFileSync(assetFile, FROM_ASSET);
  await engine.commit(tx("t1", "main", 0, [pin("Face", PINNED), pin("Gone", NOT_CACHED), ...assetOps(assetFile)]));
  const fontsDir = join(serverData, "fonts");
  mkdirSync(fontsDir, { recursive: true });
  for (const f of [PINNED, ON_ALT, UNPINNED]) writeFileSync(join(fontsDir, sha(f)), f);
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => (b === "main" || b === "alt" ? Effect.succeed(b) : Effect.fail({ code: "BRANCH_NOT_FOUND", message: b, details: {} } as FinError)),
    snapshot: (_: string, b: string) =>
      Effect.tryPromise({
        try: async () => {
          const main = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { fonts: { pins: Record<string, unknown> } }; generation: { incarnation: string; n: number } };
          if (b !== "alt") return main;
          // `alt`: main's pins and one more (no branch API needed by the service).
          const p = pin("Alt", ON_ALT);
          return { ...main, project: { ...main.project, fonts: { ...main.project.fonts, pins: { ...main.project.fonts.pins, [p.key]: p.pin } } } };
        },
        catch: toFinError,
      }),
    dirOf: (projectId: string) => (projectId === engine.projectId ? dir : undefined),
  };
  const clock = { now: 1_800_000_000_000 };
  const tokens = new CapTokens({ now: () => clock.now });
  const logs: string[] = [];
  const stage = join(serverData, "media", "font-urls");
  const urls = makeFontUrls({
    registry,
    tokens,
    fontsDir,
    stageDir: stage,
    log: (m) => logs.push(m),
    ...(options.copyDeadlineMs === undefined ? {} : { copyDeadlineMs: options.copyDeadlineMs }),
    ...(options.openOriginal === undefined ? {} : { openOriginal: options.openOriginal }),
    // Its own limiter for originals (#218), every path its own place: one test's stall is no other's.
    originals: new OriginalFs({ budget: 8, mounts: () => [] }),
  });
  const pid = engine.projectId;
  const req = (sha256: string, extra: { projectId?: string; branch?: string } = {}) => ({ projectId: extra.projectId ?? pid, sha256, ...(extra.branch === undefined ? {} : { branch: extra.branch }) });
  const url = (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }) => Effect.runPromise(fontsUrl(urls, p, req(sha256, extra)));
  const fail = async (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }): Promise<FinError> => {
    const exit = await Effect.runPromiseExit(fontsUrl(urls, p, req(sha256, extra)));
    if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
    const reason = exit.cause.reasons.find((r) => r._tag === "Fail");
    if (reason === undefined || reason._tag !== "Fail") throw new Error("expected a FinError");
    return reason.error;
  };
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  let port = 0;
  const policy = loopbackPolicy(() => port, () => []);
  const built = await Effect.runPromise(
    Scope.provide(
      makeTicketedWebSocketServer({ check: () => ({ ok: false, status: 401, reason: "badTicket" }), maxPayload: 1024, policy, media: makeMediaHttp({ tokens, cache: () => undefined, fontFile: urls.file }, policy) }),
      scope,
    ),
  );
  port = built.port;
  const get = (path: string, headers: Record<string, string> = {}, method = "GET") =>
    new Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>((resolve, reject) => {
      const r = request({ host: "127.0.0.1", port, method, path, headers: { host: `127.0.0.1:${port}`, ...headers }, agent: false }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks) }));
        res.on("error", reject);
      });
      r.on("error", reject);
      r.end();
    });
  return { pid, assetFile, stage, tokens, clock, urls, fontsDir, logs, url, fail, get };
}

describe("font URLs", () => {
  test("fonts_url_requires_project_read: the rule is project.read with the project (reach) and branch resolved", () => {
    expect(FinRpcs.requests.has("fonts.url")).toBe(true);
    expect(requiredScopes("fonts.url", { projectId: "01jp", sha256: "a".repeat(64) })).toEqual(["project.read"]);
    expect(requiredScopes("fonts.url", { projectId: "01jp", sha256: "a".repeat(64), branch: "alt" })).toEqual(["project.read"]);
    const rule = ruleOf("fonts.url");
    expect(rule.resolve).toEqual(["project", "branch"]);
    expect(rule.writes ?? []).toEqual([]);
  });

  test("fonts_url_only_pinned_by_that_project: a cached file the project does not pin is NOT_FOUND", async () => {
    const r = await rig();
    const ok = await r.url(LOCAL, sha(PINNED));
    expect(ok.url).toMatch(new RegExp(`^/media/cap/[A-Za-z0-9_-]{43}/${sha(PINNED)}$`));
    expect(ok.expiresAt).toBe(r.clock.now + CAP_TTL_MS);
    const notPinned = await r.fail(LOCAL, sha(UNPINNED));
    expect(notPinned.code).toBe("NOT_FOUND");
    // Pinned on another branch only: found there, not on main (`branch` defaults to main).
    expect((await r.fail(LOCAL, sha(ON_ALT))).code).toBe("NOT_FOUND");
    expect((await r.url(LOCAL, sha(ON_ALT), { branch: "alt" })).url).toMatch(new RegExp(`/${sha(ON_ALT)}$`));
    // Pinned, but the server has not fetched it: the project's own fact, so it is said (and what to do).
    const missing = await r.fail(LOCAL, sha(NOT_CACHED));
    expect(missing.code).toBe("FONT_MISSING");
    // fin-node's reason for a catalog file the cache lacks (`crates/fin-node/src/fonts/status.rs`).
    expect(missing.details).toEqual({ key: "Gone|400|normal", sha256: sha(NOT_CACHED), reason: "notFetched" });
    expect(missing.fix).toMatch(/fonts\.fetch/);
    // A cached file whose bytes are not its name's: never served, said as `hashMismatch` (the log has the bytes' hash).
    writeFileSync(join(r.fontsDir, sha(NOT_CACHED)), UNPINNED);
    const bad = await r.fail(LOCAL, sha(NOT_CACHED));
    expect(bad.code).toBe("FONT_MISSING");
    expect(bad.details).toMatchObject({ reason: "hashMismatch" });
    expect(r.logs.join("\n")).toMatch(/hashMismatch/);
    // A link in the cache is not followed.
    rmSync(join(r.fontsDir, sha(NOT_CACHED)));
    symlinkOrSkip(join(r.fontsDir, sha(PINNED)), join(r.fontsDir, sha(NOT_CACHED)), false);
    expect((await r.fail(LOCAL, sha(NOT_CACHED))).details).toMatchObject({ reason: "notFetched" });
  });

  test("font_token_serves_exact_bytes_with_ranges", async () => {
    const r = await rig();
    const { url } = await r.url(LOCAL, sha(PINNED));
    const whole = await r.get(url);
    expect(whole.status).toBe(200);
    expect(whole.body.equals(PINNED)).toBe(true);
    expect(whole.headers["content-length"]).toBe(String(PINNED.length));
    expect(whole.headers["content-type"]).toBe("application/octet-stream");
    expect(whole.headers["etag"]).toBe(`"sha256-${sha(PINNED)}"`);
    expect(whole.headers["accept-ranges"]).toBe("bytes");
    expect(whole.headers["cross-origin-resource-policy"]).toBe("same-origin");
    expect(whole.headers["x-content-type-options"]).toBe("nosniff");
    expect(whole.headers["content-security-policy"]).toBe("sandbox; default-src 'none'");
    expect(whole.headers["cache-control"]).toBe("private, max-age=600, immutable");
    const part = await r.get(url, { range: "bytes=100-199" });
    expect(part.status).toBe(206);
    expect(part.headers["content-range"]).toBe(`bytes 100-199/${PINNED.length}`);
    expect(part.body.equals(PINNED.subarray(100, 200))).toBe(true);
    const tail = await r.get(url, { range: "bytes=-10" });
    expect(tail.status).toBe(206);
    expect(tail.body.equals(PINNED.subarray(PINNED.length - 10))).toBe(true);
    expect((await r.get(url, { range: `bytes=${PINNED.length}-` })).status).toBe(416);
    expect((await r.get(url, { "if-none-match": `"sha256-${sha(PINNED)}"` })).status).toBe(304);
    const head = await r.get(url, {}, "HEAD");
    expect(head.status).toBe(200);
    expect(head.body.length).toBe(0);
    // Its token names its file only: another cached file's name with it is a 404.
    const [, , , token] = url.split("/");
    expect((await r.get(`/media/cap/${token}/${sha(UNPINNED)}`)).status).toBe(404);
    for (const bad of ["..", "%2e%2e", `..%2f${sha(PINNED)}`, sha(PINNED).toUpperCase(), `${sha(PINNED)}.part`]) {
      expect((await r.get(`/media/cap/${token}/${bad}`)).status, bad).toBe(404);
    }
    // A file the cache lost since the mint: a 404, not half an answer.
    rmSync(join(r.fontsDir, sha(PINNED)));
    expect((await r.get(url)).status).toBe(404);
  });

  test("font_token_revoked_with_principal: the same TTL, cap and revocation as every capability URL", async () => {
    const r = await rig();
    const tickets = new Tickets();
    tickets.onDrop((pred) => r.tokens.dropWhere(pred));
    const agent = agentOf("01agentrevokedrevokedrevo", [r.pid]);
    const mine = await r.url(agent, sha(PINNED));
    const keep = await r.url(LOCAL, sha(PINNED));
    expect((await r.get(mine.url)).status).toBe(200);
    revokeCredential({ tickets, connections: new ConnectionRegistry(), audit: { append: () => undefined } as never }, { kind: "agent", id: agent.id }, { reason: "owner" });
    expect((await r.get(mine.url)).status).toBe(404);
    expect((await r.get(keep.url)).status).toBe(200);
    // Expired: the same 404.
    r.clock.now += CAP_TTL_MS;
    expect((await r.get(keep.url)).status).toBe(404);
    // The per-principal cap counts font tokens with the rest: the oldest goes.
    const first = await r.url(LOCAL, sha(PINNED));
    for (let i = 1; i < MAX_CAP_TOKENS_PER_PRINCIPAL; i++) await r.url(LOCAL, sha(PINNED));
    expect((await r.get(first.url)).status).toBe(200);
    await r.url(LOCAL, sha(PINNED));
    expect((await r.get(first.url)).status).toBe(404);
  });

  test("one_404_for_unknown_and_out_of_reach: one NOT_FOUND over RPC, one 404 over HTTP", async () => {
    const r = await rig();
    const answers = [
      await r.fail(NOBODY, sha(PINNED)), // a project out of reach (a direct caller: the chain refuses it first)
      await r.fail(agentOf("01agentothereeeeeeeeeeeeee", ["01other"]), sha(PINNED)),
      await r.fail(LOCAL, sha(UNPINNED)), // in the cache, not pinned
      await r.fail(LOCAL, "f".repeat(64)), // nowhere
      await r.fail(LOCAL, "not-a-sha"), // not a name a file has
      await r.fail(LOCAL, sha(PINNED).toUpperCase()),
      await r.fail(LOCAL, `../${sha(PINNED)}`),
    ];
    for (const a of answers) expect(a, JSON.stringify(a)).toEqual(answers[0]);
    expect(answers[0]!.code).toBe("NOT_FOUND");
    // Over HTTP: an unknown token, a malformed one and an expired one are the same bytes.
    const { url } = await r.url(LOCAL, sha(PINNED));
    const [, , , token] = url.split("/");
    r.clock.now += CAP_TTL_MS;
    const refusals = [await r.get(url), await r.get(`/media/cap/${"A".repeat(43)}/${sha(PINNED)}`), await r.get(`/media/cap/x/${sha(PINNED)}`), await r.get(`/media/cap/${token}/${sha(UNPINNED)}`)];
    for (const x of refusals) {
      expect(x.status).toBe(404);
      expect(x.body.length).toBe(0);
      expect({ ...x.headers, date: undefined }).toEqual({ ...refusals[0]!.headers, date: undefined });
    }
    // No route without the service: a font token is a 404, and the RPC says the server has none.
    const exit = await Effect.runPromiseExit(fontsUrl(undefined, LOCAL, { projectId: r.pid, sha256: sha(PINNED) }));
    expect(Exit.isFailure(exit) && JSON.stringify(exit.cause)).toMatch(/SERVER_UNAVAILABLE/);
  });
});

/** `fh` with some of its methods replaced. */
const wrap = (fh: FileHandle, over: Record<string, unknown>): FileHandle =>
  new Proxy(fh, {
    get(t, p) {
      if (typeof p === "string" && Object.hasOwn(over, p)) return over[p];
      const v = Reflect.get(t, p, t) as unknown;
      return typeof v === "function" ? (v as (...a: unknown[]) => unknown).bind(t) : v;
    },
  });
/** Waits until `f()` holds (at most 5 s). */
async function until(f: () => boolean): Promise<void> {
  for (let i = 0; i < 500 && !f(); i++) await new Promise((r) => setTimeout(r, 10));
  if (!f()) throw new Error("timed out waiting");
}
const stagedIn = (r: Rig): string[] => (existsSync(r.stage) ? readdirSync(r.stage).sort() : []);

describe("faces pinned from a font asset", () => {
  test("asset_pin_served: the asset's own file, hash-checked, staged and served by its SHA-256", async () => {
    const r = await rig();
    expect(existsSync(join(r.fontsDir, sha(FROM_ASSET)))).toBe(false);
    const { url, expiresAt } = await r.url(LOCAL, sha(FROM_ASSET));
    expect(url).toMatch(new RegExp(`^/media/cap/[A-Za-z0-9_-]{43}/${sha(FROM_ASSET)}$`));
    expect(expiresAt).toBe(r.clock.now + CAP_TTL_MS);
    const whole = await r.get(url);
    expect(whole.status).toBe(200);
    expect(whole.body.equals(FROM_ASSET)).toBe(true);
    expect(whole.headers["content-type"]).toBe("application/octet-stream");
    expect(whole.headers["etag"]).toBe(`"sha256-${sha(FROM_ASSET)}"`);
    expect(whole.headers["content-security-policy"]).toBe("sandbox; default-src 'none'");
    const part = await r.get(url, { range: "bytes=10-19" });
    expect(part.status).toBe(206);
    expect(part.body.equals(FROM_ASSET.subarray(10, 20))).toBe(true);
    // Staged once, under its SHA-256: a second URL mints on that copy.
    expect(stagedIn(r)).toEqual([sha(FROM_ASSET)]);
    expect((await r.get((await r.url(LOCAL, sha(FROM_ASSET))).url)).body.equals(FROM_ASSET)).toBe(true);
    expect(stagedIn(r)).toEqual([sha(FROM_ASSET)]);
    // The token names its file only: another name with it is a 404.
    const [, , , token] = url.split("/");
    expect((await r.get(`/media/cap/${token}/${sha(PINNED)}`)).status).toBe(404);
    // The asset's file changes later: the URL serves the bytes that were checked; a new one is refused.
    writeFileSync(r.assetFile, UNPINNED);
    expect((await r.get(url)).body.equals(FROM_ASSET)).toBe(true);
    expect((await r.fail(LOCAL, sha(FROM_ASSET))).details).toMatchObject({ reason: "hashMismatch" });
    // A link as the asset's file is followed, as natively (only the bytes count).
    const elsewhere = join(tmp, "elsewhere.ttf");
    writeFileSync(elsewhere, FROM_ASSET);
    rmSync(r.assetFile);
    symlinkOrSkip(elsewhere, r.assetFile, false);
    expect((await r.get((await r.url(LOCAL, sha(FROM_ASSET))).url)).body.equals(FROM_ASSET)).toBe(true);
    // The cache, when it holds the file, serves first (as the native measurer reads it).
    writeFileSync(join(r.fontsDir, sha(FROM_ASSET)), FROM_ASSET);
    rmSync(r.assetFile);
    expect((await r.get((await r.url(LOCAL, sha(FROM_ASSET))).url)).body.equals(FROM_ASSET)).toBe(true);
  });

  test("asset_pin_file_missing: notFound, fixed by relinking the asset, never fonts.fetch", async () => {
    const r = await rig();
    rmSync(r.assetFile);
    const gone = await r.fail(LOCAL, sha(FROM_ASSET));
    expect(gone.code).toBe("FONT_MISSING");
    expect(gone.details).toEqual({ key: ASSET_KEY, sha256: sha(FROM_ASSET), reason: "notFound" });
    expect(gone.fix).toMatch(/relink font asset .+ to its file/);
    expect(gone.fix).not.toMatch(/fonts\.fetch/);
    // Not a regular file in its place: the same answer.
    mkdirSync(r.assetFile);
    expect(await r.fail(LOCAL, sha(FROM_ASSET))).toEqual(gone);
    expect(stagedIn(r)).toEqual([]);
    expect(r.logs.join("\n")).toMatch(/notFound/);
  });

  test("asset_pin_hash_mismatch: other bytes are never staged or served, fixed by relinking", async () => {
    const r = await rig();
    writeFileSync(r.assetFile, UNPINNED);
    const bad = await r.fail(LOCAL, sha(FROM_ASSET));
    expect(bad.code).toBe("FONT_MISSING");
    expect(bad.details).toEqual({ key: ASSET_KEY, sha256: sha(FROM_ASSET), reason: "hashMismatch" });
    expect(bad.fix).toMatch(/relink font asset/);
    expect(bad.fix).not.toMatch(/fonts\.fetch/);
    expect(r.logs.join("\n")).toMatch(new RegExp(`hashes to ${sha(UNPINNED)}`));
    // Nothing staged, no `.tmp` left; the unchanged file is answered again without a read.
    expect(stagedIn(r)).toEqual([]);
    expect(await r.fail(LOCAL, sha(FROM_ASSET))).toEqual(bad);
    // Restored as imported: served.
    writeFileSync(r.assetFile, FROM_ASSET);
    expect((await r.get((await r.url(LOCAL, sha(FROM_ASSET))).url)).body.equals(FROM_ASSET)).toBe(true);
  });

  test("asset_pin_one_copy_for_concurrent_calls: calls on the same changed file share one read", async () => {
    let opens = 0;
    let reads = 0;
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const r = await rig({
      openOriginal: async (path, flags) => {
        const fh = await open(path, flags);
        opens++;
        return wrap(fh, {
          read: async (...a: Parameters<FileHandle["read"]>) => {
            reads++;
            await gate;
            return (fh.read as (...x: unknown[]) => unknown)(...a);
          },
        });
      },
    });
    const both = Promise.all([r.url(LOCAL, sha(FROM_ASSET)), r.url(LOCAL, sha(FROM_ASSET))]);
    await until(() => opens === 2);
    release();
    const [a, b] = await both;
    expect(a.url).not.toBe(b.url);
    // One copy: one read of the bytes, one of the end.
    expect(reads).toBe(2);
    for (const u of [a, b]) expect((await r.get(u.url)).body.equals(FROM_ASSET)).toBe(true);
  });

  test("asset_pin_copy_deadline: a read that never answers (a stalled mount) is SERVER_TIMEOUT, its .tmp gone", async () => {
    // The read waits until the call has been answered, then answers (a mount that comes back).
    // One stalled for good on a promise nothing resolves would leave the copy's handle to the GC
    // (#648), which no real stalled read does (its pending call holds it).
    let closed = 0;
    let unstall = () => undefined as void;
    const back = new Promise<void>((resolve) => (unstall = resolve));
    const stalled = await rig({
      copyDeadlineMs: 50,
      openOriginal: async (path, flags) => {
        const fh = await open(path, flags);
        return wrap(fh, {
          read: async (...a: Parameters<FileHandle["read"]>) => (await back, (fh.read as (...x: unknown[]) => unknown)(...a)),
          close: async () => (closed++, fh.close()),
        });
      },
    });
    // The deadline may fire before the copy reaches the read (a slow open on a loaded host), and
    // the copy then closes the handle itself; either way it is closed exactly once.
    try {
      const late = await stalled.fail(LOCAL, sha(FROM_ASSET));
      expect(late.code).toBe("SERVER_TIMEOUT");
      expect(late.details).toEqual({ key: ASSET_KEY, waitedMs: 50 });
    } finally {
      unstall(); // a failed assert must not leave the copy holding its handles for the leak check
    }
    await until(() => closed === 1);
    expect(stagedIn(stalled)).toEqual([]);
  });

  test("asset_pin_open_deadline: an open that never answers is SERVER_TIMEOUT too", async () => {
    const neverOpens = await rig({ copyDeadlineMs: 50, openOriginal: () => new Promise(() => undefined) });
    const notOpened = await neverOpens.fail(LOCAL, sha(FROM_ASSET));
    expect(notOpened.code).toBe("SERVER_TIMEOUT");
    expect(notOpened.details).toEqual({ key: ASSET_KEY, waitedMs: 50 });
    expect(stagedIn(neverOpens)).toEqual([]);
  });

  test("asset_pin_stat_deadline: a stat that answers past the deadline is SERVER_TIMEOUT, its handle closed", async () => {
    let closed = 0;
    // The stat answers only once the call has been answered (never on the clock: no race on a busy host).
    let statLate = () => undefined as void;
    const late = new Promise<void>((resolve) => (statLate = resolve));
    const lateStat = await rig({
      copyDeadlineMs: 50,
      openOriginal: async (path, flags) => {
        const fh = await open(path, flags);
        return wrap(fh, {
          stat: async (...a: Parameters<FileHandle["stat"]>) => (await late, (fh.stat as (...x: unknown[]) => unknown)(...a)),
          close: async () => (closed++, fh.close()),
        });
      },
    });
    // As above: a slow open may let the deadline fire first; the handle is closed exactly once.
    try {
      expect((await lateStat.fail(LOCAL, sha(FROM_ASSET))).details).toEqual({ key: ASSET_KEY, waitedMs: 50 });
    } finally {
      statLate();
    }
    await until(() => closed === 1);
    expect(stagedIn(lateStat)).toEqual([]);
  });

  test("asset_pin_late_open_closed: a handle opened past the deadline is closed", async () => {
    let closed = 0;
    let opened = false;
    // The open answers only once the call has been answered (never on the clock: no race on a busy host).
    let openLate = () => undefined as void;
    const late = new Promise<void>((resolve) => (openLate = resolve));
    const lateOpen = await rig({
      copyDeadlineMs: 50,
      openOriginal: async (path, flags) => {
        await late;
        const fh = await open(path, flags);
        opened = true;
        return wrap(fh, { close: async () => (closed++, fh.close()) });
      },
    });
    expect((await lateOpen.fail(LOCAL, sha(FROM_ASSET))).code).toBe("SERVER_TIMEOUT");
    expect(opened).toBe(false);
    openLate();
    await until(() => opened && closed === 1);
  });

  test("asset_pin_copy_stops_at_deadline: a slow copy reads no further once the deadline has answered", async () => {
    let reads = 0;
    let closed = 0;
    const slow = await rig({
      copyDeadlineMs: 50,
      openOriginal: async (path, flags) => {
        const fh = await open(path, flags);
        return wrap(fh, {
          // One byte every 5 ms: 6000 bytes would take 30 s.
          read: async (buf: Buffer, off: number, _len: number, at: number) => {
            reads++;
            await new Promise((resolve) => setTimeout(resolve, 5));
            return fh.read(buf, off, 1, at);
          },
          close: async () => (closed++, fh.close()),
        });
      },
    });
    expect((await slow.fail(LOCAL, sha(FROM_ASSET))).code).toBe("SERVER_TIMEOUT");
    // The loop stops at its next chunk and gives the handle back.
    await until(() => closed === 1);
    const stopped = reads;
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(reads).toBe(stopped);
    expect(stopped).toBeLessThan(100);
    expect(stagedIn(slow)).toEqual([]);
  });
});
