// 6F Task 5 (plan Decision 18): `fonts.url {projectId, sha256, branch?}` mints a capability URL for
// a font file the project pins, read from the server's font cache (`<server-data>/fonts/<sha256>`)
// by its name alone (no path from the client), checked against its SHA-256 and served through
// `/media/cap/<token>/<sha256>` like every other capability URL: the same TTL, per-principal cap,
// stream caps and revocation. A file not pinned by the project, a project out of reach and a name
// that is not there are one `NOT_FOUND`.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import { FinRpcs, requiredScopes, ruleOf } from "@finisher/contracts";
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

const agentOf = (id: string, projects: Principal["projects"]): Principal => ({ kind: "agent", id, scopes: ["project.read"], projects, branches: "*", human: false });
const NOBODY = agentOf("01agentnoneeeeeeeeeeeeeeee", []);

let tmp: string;
let serverData: string;
const engines: Engine[] = [];
const scopes: Scope.Closeable[] = [];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-font-url-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const e of engines.splice(0)) await e.close();
  rmSync(tmp, { recursive: true, force: true });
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

const tx = (txId: string, branch: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch, baseRev, schemaVersion: 2, ops });
const pin = (family: string, file: Buffer) => ({
  op: "font.pin",
  key: `${family}|400|normal`,
  pin: { family, weight: 400, italic: false, face: 0, sha256: sha(file), size: file.length, format: "ttf", scripts: ["Latn"], source: { type: "catalog", entry: family.toLowerCase(), style: "regular", catalog: "2026.11.1" } },
});

interface Rig {
  readonly pid: string;
  readonly tokens: CapTokens;
  readonly clock: { now: number };
  readonly urls: FontUrls;
  readonly fontsDir: string;
  readonly logs: string[];
  readonly url: (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }) => Promise<{ url: string; expiresAt: number }>;
  readonly fail: (p: Principal, sha256: string, extra?: { projectId?: string; branch?: string }) => Promise<FinError>;
  readonly get: (path: string, headers?: Record<string, string>, method?: string) => Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>;
}

async function rig(): Promise<Rig> {
  const dir = join(tmp, "proj");
  const engine = await Engine.create(serverData, dir, "Fonts", "30");
  engines.push(engine);
  await engine.commit(tx("t1", "main", 0, [pin("Face", PINNED), pin("Gone", NOT_CACHED)]));
  const fontsDir = join(serverData, "fonts");
  mkdirSync(fontsDir, { recursive: true });
  for (const f of [PINNED, ON_ALT, UNPINNED]) writeFileSync(join(fontsDir, sha(f)), f);
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => (b === "main" || b === "alt" ? Effect.succeed(b) : Effect.fail({ code: "BRANCH_NOT_FOUND", message: b, details: {} } as FinError)),
    snapshot: (_: string, b: string) =>
      Effect.tryPromise({
        try: async () => {
          const main = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { fonts: { pins: Record<string, unknown> } } };
          if (b !== "alt") return main;
          // `alt`: main's pins and one more (no branch API needed by the service).
          const p = pin("Alt", ON_ALT);
          return { ...main, project: { ...main.project, fonts: { ...main.project.fonts, pins: { ...main.project.fonts.pins, [p.key]: p.pin } } } };
        },
        catch: toFinError,
      }),
  };
  const clock = { now: 1_800_000_000_000 };
  const tokens = new CapTokens({ now: () => clock.now });
  const logs: string[] = [];
  const urls = makeFontUrls({ registry, tokens, fontsDir, log: (m) => logs.push(m) });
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
  return { pid, tokens, clock, urls, fontsDir, logs, url, fail, get };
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
    expect(missing.details).toEqual({ key: "Gone|400|normal", sha256: sha(NOT_CACHED), reason: "notCached" });
    expect(missing.fix).toMatch(/fonts\.fetch/);
    // A cached file whose bytes are not its name's: never served, said as not cached (the log has why).
    writeFileSync(join(r.fontsDir, sha(NOT_CACHED)), UNPINNED);
    const bad = await r.fail(LOCAL, sha(NOT_CACHED));
    expect(bad.code).toBe("FONT_MISSING");
    expect(bad.details).toMatchObject({ reason: "hashMismatch" });
    expect(r.logs.join("\n")).toMatch(/hashMismatch/);
    // A link in the cache is not followed.
    rmSync(join(r.fontsDir, sha(NOT_CACHED)));
    symlinkSync(join(r.fontsDir, sha(PINNED)), join(r.fontsDir, sha(NOT_CACHED)));
    expect((await r.fail(LOCAL, sha(NOT_CACHED))).details).toMatchObject({ reason: "notCached" });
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
