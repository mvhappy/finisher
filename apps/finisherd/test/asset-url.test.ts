// 6F Task 12 (plan Decision 17, review focus 4): `media.url {projectId, asset, branch?}` mints a
// capability URL for the bytes of a graphic asset (image, svg, lottieTemplate, lut, matte) up to
// 64 MiB: the original is read once through a no-follow handle, staged under the server's data,
// fingerprint-checked on exactly the staged bytes and served through `/media/cap/<token>/<file>`
// like a cache entry's file. Video and audio originals (and fonts, which are Task 5's) are never
// served: they, a missing asset and a project out of reach are one `NOT_FOUND`.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, statSync, symlinkSync, truncateSync, utimesSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import { requiredScopes, ruleOf } from "@finisher/contracts";
import { Engine, probe } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { loopbackPolicy } from "../src/http/policy.ts";
import { GRAPHIC_ASSET_KINDS, MAX_ASSET_URL_BYTES, makeAssetUrls, type AssetUrls } from "../src/media/asset-url.ts";
import { CAP_TTL_MS, CapTokens, mediaUrl } from "../src/media/cap-tokens.ts";
import { makeMediaHttp } from "../src/media/http.ts";
import { LOCAL } from "../src/principal.ts";
import { makeTicketedWebSocketServer } from "../src/upgrade.ts";
import { fastFingerprint } from "./support/media.ts";

const MIB = 1024 * 1024;
const agentOf = (id: string, projects: Principal["projects"]): Principal => ({ kind: "agent", id, scopes: ["project.read"], projects, branches: "*", human: false });
const NOBODY = agentOf("01agentnoneeeeeeeeeeeeeeee", []);

let tmp: string;
let serverData: string;
const engines: Engine[] = [];
const scopes: Scope.Closeable[] = [];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-asset-url-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const e of engines.splice(0)) await e.close();
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: 2, ops });

/** `n` bytes whose value at `i` is `(i * 13 + seed) % 251`. */
const bytes = (n: number, seed = 1): Buffer => {
  const b = Buffer.alloc(n);
  for (let i = 0; i < n; i++) b[i] = (i * 13 + seed) % 251;
  return b;
};

const SVG = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#f00"/></svg>');
/** An SVG over 192 KiB, so its fingerprint samples the head, middle and tail. */
const BIG_SVG = Buffer.concat([Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><!--'), Buffer.from("x".repeat(300 * 1024)), Buffer.from("--></svg>")]);
const CUBE = Buffer.from("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n");

/** The project's files, by asset id: graphic kinds and the kinds never served. */
const FILES: Record<string, { readonly path: string; readonly data: Buffer; readonly add: Record<string, unknown> }> = {
  img: { path: "graphics/pic.png", data: bytes(5000, 3), add: { kind: "image", image: { width: 4, height: 4 } } },
  svg: { path: "graphics/logo.svg", data: SVG, add: { kind: "svg", image: { width: 4, height: 4 } } },
  bigsvg: { path: "graphics/big.svg", data: BIG_SVG, add: { kind: "svg", image: { width: 4, height: 4 } } },
  lot: { path: "graphics/anim.lottie", data: bytes(250 * 1024, 5), add: { kind: "lottieTemplate", duration: "1", lottie: { width: 4, height: 4, rate: "30", duration: "1" } } },
  lut: { path: "graphics/look.cube", data: CUBE, add: { kind: "lut", lut: { size: 2 } } },
  mat: { path: "graphics/matte.mp4", data: bytes(9000, 7), add: { kind: "matte", duration: "1", video: { width: 4, height: 4, rate: "30" } } },
  vid: { path: "media/clip.mp4", data: bytes(9000, 11), add: { kind: "media", duration: "1", video: { width: 4, height: 4, rate: "30" } } },
  aud: { path: "media/sound.wav", data: bytes(9000, 13), add: { kind: "media", duration: "1", audio: { sampleRate: 48000, channels: 2 } } },
  fnt: { path: "fonts/face.ttf", data: bytes(4000, 17), add: { kind: "font", font: { sha256: "a".repeat(64), size: 4000, format: "ttf", faces: [{ family: "Face", index: 0, italic: false, scripts: ["Latn"], weight: 400 }] } } },
};

interface Rig {
  readonly engine: Engine;
  readonly dir: string;
  readonly pid: string;
  /** The asset ids by the keys of `FILES`. */
  readonly ids: Record<string, string>;
  readonly tokens: CapTokens;
  readonly clock: { now: number };
  readonly urls: AssetUrls;
  readonly stage: string;
  readonly url: (p: Principal, asset: string, projectId?: string) => Promise<{ url: string; expiresAt: number }>;
  readonly fail: (p: Principal, asset: string, projectId?: string) => Promise<FinError>;
  readonly get: (path: string, headers?: Record<string, string>, method?: string) => Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>;
}

async function rig(options: { maxBytes?: number; files?: typeof FILES } = {}): Promise<Rig> {
  const dir = join(tmp, "proj");
  const engine = await Engine.create(serverData, dir, "Assets", "30");
  engines.push(engine);
  const files = options.files ?? FILES;
  const ops = Object.entries(files).map(([k, f]) => {
    mkdirSync(join(dir, f.path, ".."), { recursive: true });
    writeFileSync(join(dir, f.path), f.data);
    return { op: "asset.add", id: `$${k}`, path: f.path, fingerprint: fastFingerprint(join(dir, f.path)), ...f.add };
  });
  const committed = JSON.parse(await engine.commit(tx("t1", 0, ops))) as { bindings?: Record<string, string> };
  const ids = Object.fromEntries(Object.keys(files).map((k) => [k, committed.bindings?.[`$${k}`] ?? k]));
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown }, catch: toFinError }),
    dirOf: (projectId: string) => (projectId === engine.projectId ? dir : undefined),
  };
  const clock = { now: 1_800_000_000_000 };
  const tokens = new CapTokens({ now: () => clock.now });
  const stage = join(serverData, "media", "asset-urls");
  const urls = makeAssetUrls({ registry, tokens, stageDir: stage, ...(options.maxBytes === undefined ? {} : { maxBytes: options.maxBytes }) });
  const deps = { cache: { cache: undefined, status: () => Effect.void } as never, tokens, assets: urls };
  const pid = engine.projectId;
  const url = (p: Principal, asset: string, projectId = pid) => Effect.runPromise(mediaUrl(deps, p, { projectId, asset }));
  const fail = async (p: Principal, asset: string, projectId = pid): Promise<FinError> => {
    const exit = await Effect.runPromiseExit(mediaUrl(deps, p, { projectId, asset }));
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
      makeTicketedWebSocketServer({ check: () => ({ ok: false, status: 401, reason: "badTicket" }), maxPayload: 1024, policy, media: makeMediaHttp({ tokens, cache: () => undefined, assetFile: urls.file }, policy) }),
      scope,
    ),
  );
  port = built.port;
  const get = (path: string, headers: Record<string, string> = {}, method = "GET") =>
    new Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>((resolve, reject) => {
      const req = request({ host: "127.0.0.1", port, method, path, headers: { host: `127.0.0.1:${port}`, ...headers }, agent: false }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks) }));
        res.on("error", reject);
      });
      req.on("error", reject);
      req.end();
    });
  return { engine, dir, pid, ids, tokens, clock, urls, stage, url, fail, get };
}

const sha = (b: Buffer) => createHash("sha256").update(b).digest("hex");
const staged = (r: Rig): string[] => {
  try {
    return readdirSync(r.stage).sort();
  } catch {
    return [];
  }
};

describe("asset URLs", () => {
  test("asset_url_kinds_allowed: image, svg, lottieTemplate, lut and matte bytes, exactly, with ranges", async () => {
    expect([...GRAPHIC_ASSET_KINDS].sort()).toEqual(["image", "lottieTemplate", "lut", "matte", "svg"]);
    const r = await rig();
    // The fingerprint the URL checks is fin-probe's own (the probe's, for a small and a sampled file).
    for (const k of ["svg", "bigsvg"]) {
      const p = JSON.parse(await probe(join(r.dir, FILES[k]!.path))) as { fingerprint: string };
      expect(p.fingerprint, k).toBe(fastFingerprint(join(r.dir, FILES[k]!.path)));
    }
    for (const k of ["img", "svg", "bigsvg", "lot", "lut", "mat"]) {
      const data = FILES[k]!.data;
      const got = await r.url(LOCAL, r.ids[k]!);
      expect(got.expiresAt, k).toBe(r.clock.now + CAP_TTL_MS);
      expect(got.url, k).toMatch(new RegExp(`^/media/cap/[A-Za-z0-9_-]{43}/${sha(data)}$`));
      const whole = await r.get(got.url);
      expect(whole.status, k).toBe(200);
      expect(whole.body.equals(data), k).toBe(true);
      expect(whole.headers["content-type"], k).toBe("application/octet-stream");
      expect(whole.headers["cross-origin-resource-policy"], k).toBe("same-origin");
      expect(whole.headers["x-content-type-options"], k).toBe("nosniff");
      // Never a document of this origin, whatever the bytes are (an SVG with a script included).
      expect(whole.headers["content-security-policy"], k).toBe("sandbox; default-src 'none'");
      expect(whole.headers["content-disposition"], k).toBe("attachment");
      expect(whole.headers.etag, k).toBe(`"sha256-${sha(data)}"`);
      const part = await r.get(got.url, { range: "bytes=1-3" });
      expect(part.status, k).toBe(206);
      expect(part.body.equals(data.subarray(1, 4)), k).toBe(true);
      expect(part.headers["content-range"], k).toBe(`bytes 1-3/${data.length}`);
      const head = await r.get(got.url, {}, "HEAD");
      expect(head.status, k).toBe(200);
      expect(head.headers["content-length"], k).toBe(String(data.length));
      expect(head.body.length, k).toBe(0);
    }
    // Staged once per content (a second URL for the same bytes shares the staged file).
    const again = await r.url(LOCAL, r.ids.svg!);
    expect((await r.get(again.url)).body.equals(SVG)).toBe(true);
    expect(staged(r)).toEqual(["img", "svg", "bigsvg", "lot", "lut", "mat"].map((k) => sha(FILES[k]!.data)).sort());
    // The original changing after the URL was minted does not change what it serves.
    const lut = await r.url(LOCAL, r.ids.lut!);
    writeFileSync(join(r.dir, FILES.lut!.path), "LUT_3D_SIZE 2\nchanged\n");
    expect((await r.get(lut.url)).body.equals(CUBE)).toBe(true);
  });

  test("asset_url_refuses_video_and_audio_originals: one NOT_FOUND, as a missing asset", async () => {
    const r = await rig();
    const missing = await r.fail(LOCAL, "as-not-there");
    expect(missing.code).toBe("NOT_FOUND");
    for (const k of ["vid", "aud", "fnt"]) {
      const e = await r.fail(LOCAL, r.ids[k]!);
      // The same answer to the byte: nothing says the asset exists, or what kind it is.
      expect(JSON.stringify(e), k).toBe(JSON.stringify(missing));
    }
    // A project out of reach is that answer too, for an asset it has (and for one it has not).
    expect(JSON.stringify(await r.fail(NOBODY, r.ids.svg!))).toBe(JSON.stringify(missing));
    expect(JSON.stringify(await r.fail(NOBODY, "as-not-there"))).toBe(JSON.stringify(missing));
    expect(JSON.stringify(await r.fail(agentOf("01agentothereeeeeeeeeeeeee", ["01jpother0000000000000000"]), r.ids.img!))).toBe(JSON.stringify(missing));
    // Nothing was minted or staged for any refusal.
    expect(r.tokens.size).toBe(0);
    expect(staged(r)).toEqual([]);
  });

  test("asset_url_64mib_cap: at most 64 MiB, refused before a byte is copied", async () => {
    expect(MAX_ASSET_URL_BYTES).toBe(64 * MIB);
    // At the cap and one byte past it (a lowered cap: the same check).
    const small = await rig({ maxBytes: 5000, files: { img: FILES.img!, svg: FILES.svg!, mat: FILES.mat! } });
    expect((await small.get((await small.url(LOCAL, small.ids.img!)).url)).body.equals(FILES.img!.data)).toBe(true);
    const over = await small.fail(LOCAL, small.ids.mat!);
    expect(over.code).toBe("ASSET_TOO_LARGE");
    expect(over.details).toMatchObject({ asset: small.ids.mat, bytes: 9000, max: 5000 });
    for (const e of engines.splice(0)) await e.close();
    rmSync(join(tmp, "proj"), { recursive: true, force: true });
    rmSync(serverData, { recursive: true, force: true });
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    // The real cap: a 64 MiB + 1 file (sparse) is refused by its size alone.
    const big = await rig({ files: { mat: { ...FILES.mat!, data: Buffer.from("m") } } });
    const path = join(big.dir, FILES.mat!.path);
    const at = statSync(path);
    truncateSync(path, 64 * MIB + 1);
    utimesSync(path, at.atime, at.mtime);
    const e = await big.fail(LOCAL, big.ids.mat!);
    expect(e.code).toBe("ASSET_TOO_LARGE");
    expect(e.details).toMatchObject({ bytes: 64 * MIB + 1, max: 64 * MIB });
    expect(big.tokens.size).toBe(0);
    expect(staged(big)).toEqual([]);
  });

  test("asset_url_fingerprint_moved_refused: ASSET_CHANGED, and nothing is served", async () => {
    const r = await rig();
    // New bytes of the same size.
    writeFileSync(join(r.dir, FILES.img!.path), bytes(5000, 99));
    const e = await r.fail(LOCAL, r.ids.img!);
    expect(e.code).toBe("ASSET_CHANGED");
    expect(e.details).toMatchObject({ asset: r.ids.img, reason: "fingerprint" });
    // The same bytes with another mtime are another fingerprint too (as for every original).
    const svg = join(r.dir, FILES.svg!.path);
    utimesSync(svg, new Date(1_000_000), new Date(1_000_000));
    expect((await r.fail(LOCAL, r.ids.svg!)).code).toBe("ASSET_CHANGED");
    // Swapped for a link (to a file with the old bytes): never followed.
    const lut = join(r.dir, FILES.lut!.path);
    writeFileSync(join(tmp, "elsewhere.cube"), CUBE);
    rmSync(lut);
    symlinkSync(join(tmp, "elsewhere.cube"), lut);
    expect((await r.fail(LOCAL, r.ids.lut!)).code).toBe("ASSET_CHANGED");
    // Gone: the original is missing, which is no secret to a caller who reaches the project.
    rmSync(join(r.dir, FILES.mat!.path));
    expect((await r.fail(LOCAL, r.ids.mat!)).code).toBe("FILE_NOT_FOUND");
    // A folder where the file was.
    rmSync(join(r.dir, FILES.lot!.path));
    mkdirSync(join(r.dir, FILES.lot!.path));
    expect((await r.fail(LOCAL, r.ids.lot!)).code).toBe("ASSET_CHANGED");
    expect(r.tokens.size).toBe(0);
    expect(staged(r)).toEqual([]);
  });

  test("asset_url_reach_and_scope: project.read and reach over the project; the token is the principal's, for its file", async () => {
    // The chain's rule: `project.read`, with the payload's project resolved (reach) and its branch.
    expect(requiredScopes("media.url", { projectId: "01jp", asset: "as1" })).toEqual(["project.read"]);
    expect(requiredScopes("media.url", { key: "k", file: "proxy.mp4" })).toEqual(["project.read"]);
    expect(ruleOf("media.url").resolve).toEqual(["project", "branch"]);
    const r = await rig();
    const mine = agentOf("01agentmineeeeeeeeeeeeeeee", [r.pid]);
    const every = agentOf("01agenteveryeeeeeeeeeeeeee", "*");
    const a = await r.url(mine, r.ids.svg!);
    const b = await r.url(every, r.ids.img!);
    expect((await r.get(a.url)).status).toBe(200);
    expect((await r.get(b.url)).status).toBe(200);
    // A token names its own staged file only: another file's name with it is a 404.
    const [, , , token] = a.url.split("/");
    expect((await r.get(`/media/cap/${token}/${sha(FILES.img!.data)}`)).status).toBe(404);
    for (const bad of ["..", "%2e%2e", `${sha(SVG)}/..`, `..%2f${sha(SVG)}`, sha(SVG).toUpperCase(), `.${sha(SVG)}`]) {
      expect((await r.get(`/media/cap/${token}/${bad}`)).status, bad).toBe(404);
    }
    // Expired: the same 404 as an unknown token.
    r.clock.now += CAP_TTL_MS;
    expect((await r.get(a.url)).status).toBe(404);
    r.clock.now -= CAP_TTL_MS;
    // Revoked with its principal (the one revoke path): its tokens go, others stay.
    const c = await r.url(mine, r.ids.lut!);
    expect(r.tokens.dropWhere((p) => p.id === mine.id)).toBeGreaterThan(0);
    expect((await r.get(c.url)).status).toBe(404);
    expect((await r.get(b.url)).status).toBe(200);
  });

  test("staged bytes go with their tokens: a later mint sweeps files no live token names", async () => {
    const r = await rig();
    await r.url(LOCAL, r.ids.img!);
    await r.url(LOCAL, r.ids.svg!);
    expect(staged(r)).toHaveLength(2);
    r.clock.now += CAP_TTL_MS + 1;
    await r.url(LOCAL, r.ids.lut!);
    expect(staged(r)).toEqual([sha(CUBE)]);
    // A stray file (an earlier run's, a crashed copy) is swept too; so is everything at start.
    writeFileSync(join(r.stage, ".stray.tmp"), "x");
    writeFileSync(join(r.stage, "f".repeat(64)), "x");
    await r.urls.sweep();
    expect(staged(r)).toEqual([sha(CUBE)]);
    r.clock.now += CAP_TTL_MS + 1;
    await r.urls.sweep();
    expect(staged(r)).toEqual([]);
  });

  test("without the service (no server data), the asset form is SERVER_UNAVAILABLE", async () => {
    const tokens = new CapTokens();
    const exit = await Effect.runPromiseExit(mediaUrl({ cache: { cache: undefined, status: () => Effect.void } as never, tokens }, LOCAL, { projectId: "01jp", asset: "as1" }));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(JSON.stringify(exit)).toContain("SERVER_UNAVAILABLE");
  });
});
