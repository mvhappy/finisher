// 6F Task 12 (plan Decision 17, review focus 4): `media.url {projectId, asset, branch?}` mints a
// capability URL for the bytes of a graphic asset (image, svg, lottieTemplate, lut, matte) up to
// 64 MiB: the original (links followed, as fin-probe does) is read once through one handle, staged
// under the server's data, fingerprint-checked on exactly the staged bytes and served through
// `/media/cap/<token>/<file>` like a cache entry's file. Video and audio originals (and fonts,
// which are Task 5's) are never served: they, a missing asset and a project out of reach are one
// `NOT_FOUND`; every file that is not the one the model fingerprinted is one `ASSET_CHANGED`.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readlinkSync, realpathSync, rmSync, statSync, truncateSync, utimesSync, writeFileSync } from "node:fs";
import { open, stat, type FileHandle } from "node:fs/promises";
import type { BigIntStats } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import type { FinError, Principal } from "@finisher/contracts";
import { requiredScopes, ruleOf } from "@finisher/contracts";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, probe } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { toFinError } from "../src/errors.ts";
import { loopbackPolicy } from "../src/http/policy.ts";
import { GRAPHIC_ASSET_KINDS, MAX_ASSET_URL_BYTES, makeAssetUrls, type AssetUrls } from "../src/media/asset-url.ts";
import { CAP_TTL_MS, CapTokens, mediaUrl } from "../src/media/cap-tokens.ts";
import { type DeadlineTimers, OriginalFs } from "../src/media/original-fs.ts";
import { makeMediaHttp } from "../src/media/http.ts";
import { LOCAL } from "../src/principal.ts";
import { makeTicketedWebSocketServer } from "../src/upgrade.ts";
import { deadline as guardDeadline } from "./support/hang-guard.ts";
import { fastFingerprint } from "./support/media.ts";
import { symlinkOrSkip, tryFileLink } from "./support/link-or-skip.ts";

const WIN = process.platform === "win32";

/** Moves `path`'s ctime and nothing else: a mode change, which on Windows only the read-only bit is (set, then cleared; #495). */
function moveCtime(path: string): void {
  if (WIN) {
    chmodSync(path, 0o444);
    chmodSync(path, 0o666);
  } else chmodSync(path, 0o640);
}

const MIB = 1024 * 1024;
const agentOf = (id: string, projects: Principal["projects"]): Principal => ({ kind: "agent", id, scopes: ["project.read"], projects, branches: "*", human: false });
const NOBODY = agentOf("01agentnoneeeeeeeeeeeeeeee", []);

let tmp: string;
let serverData: string;
const engines: Engine[] = [];
const scopes: Scope.Closeable[] = [];

// Every handle a test's copies open is closed by the time it ends (#518, #647). One left open
// is found two ways after each test: a forced GC closes an unreachable one, which Node 24
// reports as a process warning ("Closing file descriptor N on garbage collection") and newer
// Node as an uncaught `ERR_INVALID_STATE`; one still reachable (a copy waiting on something
// the test holds) is still open under the test's folder. Once after the last test, the GC again.
setFlagsFromString("--expose-gc");
const gc = runInNewContext("gc") as () => void;
const gcClosed: string[] = [];
const onUncaught = (e: unknown) => {
  const err = e as { code?: unknown; message?: unknown } | null;
  if (err?.code === "ERR_INVALID_STATE" && String(err.message).includes("garbage collection")) gcClosed.push(String(err.message));
};
const onWarning = (w: Error) => {
  if (w.name === "Warning" && /on garbage collection/.test(w.message)) gcClosed.push(w.message);
};
/** The handles a forced GC closes now. */
async function closedByGc(): Promise<string[]> {
  for (let i = 0; i < 3; i++) {
    gc();
    await new Promise((r) => setImmediate(r));
  }
  return gcClosed.splice(0);
}
beforeAll(() => {
  process.on("uncaughtException", onUncaught);
  process.on("warning", onWarning);
});
afterAll(async () => {
  try {
    expect(await closedByGc(), "FileHandles closed by the GC").toEqual([]);
  } finally {
    process.off("uncaughtException", onUncaught);
    process.off("warning", onWarning);
  }
});
/**
 * The files under `dir` this process holds open (Linux's `/proc`; elsewhere none are known). A
 * handle left open by a copy that never ends is found here even while it is still reachable,
 * when no GC can close it.
 */
function openUnder(dir: string): string[] {
  let fds: string[];
  try {
    fds = readdirSync("/proc/self/fd");
  } catch {
    return [];
  }
  return fds.flatMap((fd) => {
    try {
      const target = readlinkSync(join("/proc/self/fd", fd));
      return target.startsWith(dir + sep) ? [target] : [];
    } catch {
      return [];
    }
  });
}

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-asset-url-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const e of engines.splice(0)) await e.close();
  // In one hook, so a leak fails the test that made it (never the next one).
  const closed = await closedByGc();
  // A released copy may still be closing its handle on the threadpool: give it up to 1 s, so
  // only a handle that stays open fails (a loaded host must not flake the check).
  let left = openUnder(tmp);
  for (let waited = 0; left.length > 0 && waited < 1000; waited += 20) {
    await new Promise((r) => setTimeout(r, 20));
    left = openUnder(tmp);
  }
  rmSync(tmp, { recursive: true, force: true });
  expect({ closedByGc: closed, leftOpen: left }, "FileHandles the test's copies did not close").toEqual({ closedByGc: [], leftOpen: [] });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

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
interface FileSpec {
  readonly path: string;
  readonly data: Buffer;
  readonly add: Record<string, unknown>;
  /** Grown (sparse) to this size before it is fingerprinted. */
  readonly sparse?: number;
  /** The data lives at `<tmp>/<link>`, and `path` is a link to it. */
  readonly link?: string;
}

const FILES: Record<string, FileSpec> = {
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
  /** The rig's own limiter for originals. */
  readonly originals: OriginalFs;
  readonly url: (p: Principal, asset: string, projectId?: string) => Promise<{ url: string; expiresAt: number }>;
  readonly fail: (p: Principal, asset: string, projectId?: string) => Promise<FinError>;
  readonly get: (path: string, headers?: Record<string, string>, method?: string) => Promise<{ status: number; headers: Record<string, string | string[] | undefined>; body: Buffer }>;
}

interface RigOptions {
  readonly maxBytes?: number;
  readonly files?: typeof FILES;
  readonly copyDeadlineMs?: number;
  /** Opens an original (default `fs.open`): tests hang or count reads. */
  readonly openOriginal?: (path: string, flags: number) => Promise<FileHandle>;
  /** Stats an original by its path (default `fs.stat`): tests count them. */
  readonly statOriginal?: (path: string) => Promise<BigIntStats>;
  /** Creates a staged copy (default `fs.open(…, "wx+")`): tests count copies. */
  readonly openStage?: (path: string) => Promise<FileHandle>;
  /** Copies at once at most: the budget of the rig's own limiter for originals (default 2; #218). */
  readonly maxCopies?: number;
  /** Where staged bytes go (default `<server-data>/media/asset-urls`). */
  readonly stageDir?: string;
  readonly logs?: string[];
  /** The log itself (default: into `logs`). */
  readonly log?: (m: string) => void;
  /** The project folder's name under the test's folder (default `proj`). */
  readonly dirName?: string;
  /** The limiter's deadline timers (default the wall clock): `manualTimers` runs a deadline out only when the test says. */
  readonly timers?: DeadlineTimers;
}

async function rig(options: RigOptions = {}): Promise<Rig> {
  const dir = join(tmp, options.dirName ?? "proj");
  const engine = await Engine.create(serverData, dir, "Assets", "30");
  engines.push(engine);
  const files = options.files ?? FILES;
  const ops = Object.entries(files).map(([k, f]) => {
    mkdirSync(join(dir, f.path, ".."), { recursive: true });
    const at = f.link === undefined ? join(dir, f.path) : join(tmp, f.link);
    // Two assets may name one file (one path, or through links): it is written once, so one
    // fingerprint holds for both (no file link needed, so Windows without the privilege runs it).
    if (!existsSync(at)) writeFileSync(at, f.data);
    if (f.sparse !== undefined) truncateSync(at, f.sparse);
    if (f.link !== undefined && !existsSync(join(dir, f.path))) symlinkOrSkip(at, join(dir, f.path), false);
    return { op: "asset.add", id: `$${k}`, location: { root: { kind: "project" }, path: f.path }, fingerprint: fastFingerprint(join(dir, f.path)), ...f.add };
  });
  const committed = JSON.parse(await engine.commit(tx("t1", 0, ops))) as { bindings?: Record<string, string> };
  const ids = Object.fromEntries(Object.keys(files).map((k) => [k, committed.bindings?.[`$${k}`] ?? k]));
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
    dirOf: (projectId: string) => (projectId === engine.projectId ? dir : undefined),
  };
  const clock = { now: 1_800_000_000_000 };
  const tokens = new CapTokens({ now: () => clock.now });
  const stage = options.stageDir ?? join(serverData, "media", "asset-urls");
  const logs = options.logs;
  // Its own limiter, every path its own place (no mount table), so one test's hang is no other's.
  const originals = new OriginalFs({ budget: options.maxCopies ?? 2, perMount: options.maxCopies ?? 2, mounts: () => [], ...(options.timers === undefined ? {} : { timers: options.timers }) });
  const urls = makeAssetUrls({
    registry,
    tokens,
    stageDir: stage,
    ...(options.maxBytes === undefined ? {} : { maxBytes: options.maxBytes }),
    ...(options.copyDeadlineMs === undefined ? {} : { copyDeadlineMs: options.copyDeadlineMs }),
    ...(options.openOriginal === undefined ? {} : { openOriginal: options.openOriginal }),
    ...(options.statOriginal === undefined ? {} : { statOriginal: options.statOriginal }),
    ...(options.openStage === undefined ? {} : { openStage: options.openStage }),
    originals,
    ...(options.log !== undefined ? { log: options.log } : logs === undefined ? {} : { log: (m: string) => logs.push(m) }),
  });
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
  return { engine, dir, pid, ids, tokens, clock, urls, stage, originals, url, fail, get };
}

const sha = (b: Buffer) => createHash("sha256").update(b).digest("hex");

/** `fh` with some of its methods replaced. */
const wrap = (fh: FileHandle, over: Record<string, unknown>): FileHandle =>
  new Proxy(fh, {
    get(t, p) {
      if (typeof p === "string" && Object.hasOwn(over, p)) return over[p];
      const v = Reflect.get(t, p, t) as unknown;
      return typeof v === "function" ? (v as (...a: unknown[]) => unknown).bind(t) : v;
    },
  });
/**
 * `fh` whose reads past the first `after` wait for `gate` (a stalled mount; `onHold` says one waits). A test opens its
 * gate before it ends: a read stalled for good on a promise nothing resolves leaves the copy's
 * handles to the GC (#518), which no real stalled read does (its pending call holds them).
 */
const hang = (fh: FileHandle, after: number, gate: Promise<void>, onHold?: () => void): FileHandle => {
  let n = 0;
  return wrap(fh, {
    read: async (...args: unknown[]) => {
      if (n++ >= after) {
        onHold?.();
        await gate;
      }
      return Reflect.apply(fh.read, fh, args) as Promise<unknown>;
    },
  });
};
/** A gate and its opener. */
const gate = (): { wait: Promise<void>; open: () => void } => {
  let open = () => undefined as void;
  const wait = new Promise<void>((r) => (open = r));
  return { wait, open };
};
const ends = (suffix: string) => (p: string) => p.endsWith(suffix);
/** Waits until `f()` holds (5 s, at least the test's timeout under load: `hang-guard.ts`). */
async function until(f: () => boolean): Promise<void> {
  const end = guardDeadline(5000);
  while (!f() && Date.now() < end) await new Promise((r) => setTimeout(r, 10));
  if (!f()) throw new Error("timed out waiting");
}
/**
 * Deadline timers that fire only when the test moves them (`advance`): a copy held past its
 * deadline is past it however slow the host, and a retry's deadline never runs out under load.
 */
function manualTimers(): DeadlineTimers & { advance(ms: number): void } {
  let t = 0;
  const due: { at: number; f: () => void }[] = [];
  return {
    now: () => t,
    after: (ms, f) => {
      const e = { at: t + ms, f };
      due.push(e);
      return () => void (due.includes(e) && due.splice(due.indexOf(e), 1));
    },
    advance: (ms) => {
      t += ms;
      for (const e of due.filter((d) => d.at <= t).sort((a, b) => a.at - b.at)) {
        if (!due.includes(e)) continue;
        due.splice(due.indexOf(e), 1);
        e.f();
      }
    },
  };
}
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
    // The cap, never the file's size (review 5: no size of a file the caller only named).
    expect(over.details).toEqual({ asset: small.ids.mat, max: 5000 });
    for (const e of engines.splice(0)) await e.close();
    rmSync(join(tmp, "proj"), { recursive: true, force: true });
    rmSync(serverData, { recursive: true, force: true });
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    // The real cap: a 64 MiB + 1 file (sparse) whose fingerprint is the model's is refused by its size.
    const big = await rig({ files: { mat: { ...FILES.mat!, data: Buffer.from("m"), sparse: 64 * MIB + 1 } } });
    const e = await big.fail(LOCAL, big.ids.mat!);
    expect(e.code).toBe("ASSET_TOO_LARGE");
    expect(e.details).toEqual({ asset: big.ids.mat, max: 64 * MIB });
    // Grown past the cap since it was added: not the file fingerprinted, so the one ASSET_CHANGED.
    const path = join(big.dir, FILES.mat!.path);
    const at = statSync(path);
    truncateSync(path, 64 * MIB + 2);
    utimesSync(path, at.atime, at.mtime);
    const grown = await big.fail(LOCAL, big.ids.mat!);
    expect(grown.code).toBe("ASSET_CHANGED");
    expect(grown.details).toEqual({ asset: big.ids.mat });
    expect(big.tokens.size).toBe(0);
    expect(staged(big)).toEqual([]);
  });

  test("asset_url_fingerprint_moved_refused: one ASSET_CHANGED for every file that is not the one added, and nothing is served", async () => {
    const logs: string[] = [];
    const r = await rig({ logs });
    /** The answer with its asset id taken out: the same for every refusal (review 5). */
    const answer = async (k: string) => {
      const e = await r.fail(LOCAL, r.ids[k]!);
      expect(e.code, k).toBe("ASSET_CHANGED");
      expect(e.details, k).toEqual({ asset: r.ids[k] });
      return JSON.stringify(e).replaceAll(r.ids[k]!, "<asset>");
    };
    const answers: string[] = [];
    // New bytes of the same size.
    writeFileSync(join(r.dir, FILES.img!.path), bytes(5000, 99));
    answers.push(await answer("img"));
    // Swapped for a link to a file with other bytes of the same size: followed, and checked by content.
    const lut = join(r.dir, FILES.lut!.path);
    writeFileSync(join(tmp, "elsewhere.cube"), Buffer.from(CUBE.toString().replace("1 1 1\n", "1 1 0\n")));
    rmSync(lut);
    // (A host without the file-symlink privilege leaves it gone, which the next case covers.)
    if (tryFileLink(join(tmp, "elsewhere.cube"), lut)) answers.push(await answer("lut"));
    // Gone.
    rmSync(join(r.dir, FILES.mat!.path));
    answers.push(await answer("mat"));
    // A folder where the file was.
    rmSync(join(r.dir, FILES.lot!.path));
    mkdirSync(join(r.dir, FILES.lot!.path));
    answers.push(await answer("lot"));
    // A FIFO (never blocks; Windows makes none, #499), and an empty file.
    if (!WIN) {
      rmSync(join(r.dir, FILES.bigsvg!.path));
      execFileSync("mkfifo", [join(r.dir, FILES.bigsvg!.path)]);
      answers.push(await answer("bigsvg"));
    }
    writeFileSync(join(r.dir, FILES.img!.path), "");
    answers.push(await answer("img"));
    // Unreadable (not as root, who reads anything; Windows' mode bits cannot make a file unreadable).
    if (!WIN && process.getuid?.() !== 0) {
      writeFileSync(join(r.dir, FILES.img!.path), FILES.img!.data);
      chmodSync(join(r.dir, FILES.img!.path), 0o000);
      answers.push(await answer("img"));
      chmodSync(join(r.dir, FILES.img!.path), 0o600);
    }
    expect(new Set(answers).size).toBe(1);
    // Other bytes again (the restored ones are the file added: fp2 reads no mtime).
    writeFileSync(join(r.dir, FILES.img!.path), bytes(5000, 99));
    // Relinked or added again: `fin asset reprobe` is for media assets only.
    const one = await r.fail(LOCAL, r.ids.img!);
    expect(one.fix).not.toMatch(/reprobe/);
    expect(one.fix).toMatch(/relink|add/i);
    // The reason is the server log's alone.
    const logged = logs.join("\n");
    for (const reason of ["fingerprint", "missing", "notAFile", "empty"]) expect(logged).toContain(reason);
    expect(r.tokens.size).toBe(0);
    expect(staged(r)).toEqual([]);
  });

  test("asset_url_follows_links: a linked original is served as fin-probe reads it; a link to a FIFO or a folder is refused", async () => {
    const r = await rig({ files: { img: { ...FILES.img!, path: "graphics/linked.png", link: "real.png" }, svg: FILES.svg! } });
    const got = await r.url(LOCAL, r.ids.img!);
    expect((await r.get(got.url)).body.equals(FILES.img!.data)).toBe(true);
    // The link now names a FIFO, then a folder (and the first copy's token has expired, so the
    // original is read again): no regular file, the one answer.
    r.clock.now += CAP_TTL_MS + 1;
    rmSync(join(tmp, "real.png"));
    // Windows makes no FIFO (#499): the folder alone there.
    if (!WIN) {
      execFileSync("mkfifo", [join(tmp, "real.png")]);
      const fifo = await r.fail(LOCAL, r.ids.img!);
      expect(fifo.code).toBe("ASSET_CHANGED");
      expect(fifo.details).toEqual({ asset: r.ids.img });
      rmSync(join(tmp, "real.png"));
    }
    mkdirSync(join(tmp, "real.png"));
    expect((await r.fail(LOCAL, r.ids.img!)).code).toBe("ASSET_CHANGED");
  });

  test("asset_url_changed_while_copied: a file whose ctime moves during the copy is refused", async () => {
    const logs: string[] = [];
    let touched = false;
    const r = await rig({
      logs,
      openOriginal: async (path, flags) => {
        const fh = await open(path, flags);
        return wrap(fh, {
          read: async (...args: unknown[]) => {
            // Its mode changes between two reads: size, mtime and bytes stay, the ctime does not.
            if (!touched && path.endsWith("pic.png")) {
              touched = true;
              moveCtime(path);
            }
            return Reflect.apply(fh.read, fh, args) as Promise<unknown>;
          },
        });
      },
    });
    const e = await r.fail(LOCAL, r.ids.img!);
    expect(e.code).toBe("ASSET_CHANGED");
    expect(touched).toBe(true);
    expect(logs.join("\n")).toContain("changedWhileCopied");
    expect(staged(r)).toEqual([]);
  });

  test("asset_url_copy_outside_the_lock: a stuck copy blocks no other mint, and the sweep leaves its .tmp alone", async () => {
    const stuck = (path: string) => path.endsWith("pic.png");
    const held = gate();
    // The in-place fingerprint reads, then the copy hangs (its `.tmp` made).
    const r = await rig({ openOriginal: async (path, flags) => (stuck(path) ? hang(await open(path, flags), 1, held.wait) : open(path, flags)) });
    const first = r.url(LOCAL, r.ids.img!);
    let settled = false;
    void first.then(() => (settled = true), () => (settled = true));
    await until(() => staged(r).some((n) => n.endsWith(".tmp")));
    const tmpName = staged(r).find((n) => n.endsWith(".tmp"))!;
    // Another mint, and a sweep, while the first copy hangs.
    const other = await r.url(LOCAL, r.ids.svg!);
    expect((await r.get(other.url)).body.equals(SVG)).toBe(true);
    await r.urls.sweep();
    expect(staged(r)).toContain(tmpName);
    expect(settled).toBe(false);
    // Its reads come back: the copy ends (its handles closed) and serves.
    held.open();
    expect((await r.get((await first).url)).body.equals(FILES.img!.data)).toBe(true);
    expect(staged(r)).not.toContain(tmpName);
  });

  test("asset_url_copy_deadline: a copy past its deadline fails with a retryable SERVER_TIMEOUT and leaves nothing", async () => {
    const release = gate();
    const timers = manualTimers();
    let held = 0;
    const r = await rig({ copyDeadlineMs: 150, timers, openOriginal: async (path, flags) => (path.endsWith("pic.png") ? hang(await open(path, flags), 1, release.wait, () => held++) : open(path, flags)) });
    // The deadline runs out while a read is held (never before the copy reaches it).
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => held === 1);
    timers.advance(150);
    const e = await timedOut;
    expect(e.code).toBe("SERVER_TIMEOUT");
    expect(e.details).toEqual({ asset: r.ids.img, waitedMs: 150 });
    expect(e.fix).toMatch(/again/);
    expect(staged(r).filter((n) => n.endsWith(".tmp"))).toEqual([]);
    // Once the file reads again (and the late copy has ended, its bytes dropped), so does the URL.
    release.open();
    await until(() => r.originals.running === 0);
    const got = await r.url(LOCAL, r.ids.img!);
    expect((await r.get(got.url)).body.equals(FILES.img!.data)).toBe(true);
    expect(staged(r)).toEqual([sha(FILES.img!.data)]);
  });

  test("asset_url_reuses_a_live_copy: a second URL for the same original is the same live token, without a copy", async () => {
    const opened: string[] = [];
    const r = await rig({ openOriginal: (path, flags) => (opened.push(path), open(path, flags)) });
    const a = await r.url(LOCAL, r.ids.svg!);
    const b = await r.url(LOCAL, r.ids.svg!);
    expect(opened.filter((p) => p.endsWith("logo.svg"))).toHaveLength(1);
    // media.url is idempotent: the same live token again (6F Task 24, #810).
    expect(b.url).toBe(a.url);
    expect(b.url.split("/").pop()).toBe(sha(SVG));
    expect((await r.get(b.url)).body.equals(SVG)).toBe(true);
    // The original's ctime moved (same bytes, same mtime): checked again, so read again.
    moveCtime(join(r.dir, FILES.svg!.path));
    await r.url(LOCAL, r.ids.svg!);
    expect(opened.filter((p) => p.endsWith("logo.svg"))).toHaveLength(2);
    // Once no live token names the copy, the original is read again.
    r.clock.now += CAP_TTL_MS + 1;
    await r.url(LOCAL, r.ids.svg!);
    expect(opened.filter((p) => p.endsWith("logo.svg"))).toHaveLength(3);
  });

  test("asset_url_fingerprint_before_copy: a file that is not the model's is refused without a byte copied", async () => {
    const copies: string[] = [];
    const r = await rig({ openStage: (p) => (copies.push(p), open(p, "wx+", 0o600)) });
    writeFileSync(join(r.dir, FILES.img!.path), bytes(5000, 99));
    writeFileSync(join(r.dir, FILES.bigsvg!.path), Buffer.concat([BIG_SVG, Buffer.from("x")]));
    for (const k of ["img", "bigsvg"]) expect((await r.fail(LOCAL, r.ids[k]!)).code, k).toBe("ASSET_CHANGED");
    expect(copies).toEqual([]);
    expect(staged(r)).toEqual([]);
    // The model's own file is copied (once).
    await r.url(LOCAL, r.ids.svg!);
    expect(copies).toHaveLength(1);
  });

  test("asset_url_stat_before_open: a path that is no regular file is refused without opening it", async () => {
    const opened: string[] = [];
    const r = await rig({ openOriginal: (p, f) => (opened.push(p), open(p, f)) });
    // Windows has no FIFO to make (#499): the folder case alone there.
    const notFiles = WIN ? ["lot"] : ["bigsvg", "lot"];
    if (!WIN) {
      rmSync(join(r.dir, FILES.bigsvg!.path));
      execFileSync("mkfifo", [join(r.dir, FILES.bigsvg!.path)]);
    }
    rmSync(join(r.dir, FILES.lot!.path));
    mkdirSync(join(r.dir, FILES.lot!.path));
    for (const k of notFiles) expect((await r.fail(LOCAL, r.ids[k]!)).code, k).toBe("ASSET_CHANGED");
    expect(opened).toEqual([]);
  });

  test("asset_url_hung_copies: a retry while a copy still hangs never opens again, and hung copies are capped", async () => {
    const release = gate();
    const opened: string[] = [];
    const statted: string[] = [];
    const stuck = (p: string) => p.endsWith("pic.png") || p.endsWith("look.cube");
    const timers = manualTimers();
    let held = 0;
    const r = await rig({
      copyDeadlineMs: 150,
      timers,
      maxCopies: 2,
      openOriginal: async (p, f) => (opened.push(p), stuck(p) ? hang(await open(p, f), 0, release.wait, () => held++) : open(p, f)),
      statOriginal: (p) => (statted.push(p), stat(p, { bigint: true })),
    });
    const count = (xs: string[], suffix: string) => xs.filter(ends(suffix)).length;
    // The deadline runs out while its read is held (never before the copy reaches it).
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => held === 1);
    timers.advance(150);
    const first = await timedOut;
    expect(first.code).toBe("SERVER_TIMEOUT");
    expect(first.fix).toMatch(/again/);
    // Retried while the first copy still hangs: answered at once, the file not touched again.
    for (let i = 0; i < 3; i++) expect((await r.fail(LOCAL, r.ids.img!)).code).toBe("SERVER_TIMEOUT");
    expect(count(opened, "pic.png")).toBe(1);
    expect(count(statted, "pic.png")).toBe(1);
    // A second hung copy fills the cap: any other copy is refused at once, before its file is touched.
    expect((await r.fail(LOCAL, r.ids.lut!)).code).toBe("SERVER_TIMEOUT");
    const full = await r.fail(LOCAL, r.ids.svg!);
    expect(full.code).toBe("SERVER_TIMEOUT");
    // Refused at once: no wait for a place (no timer ran).
    expect(full.details).toEqual({ asset: r.ids.svg, waitedMs: 0 });
    expect(count(opened, "logo.svg") + count(statted, "logo.svg")).toBe(0);
    // Once the reads come back, the slots and the paths are free again.
    release.open();
    await until(() => r.originals.running === 0);
    const ok = await r.url(LOCAL, r.ids.svg!);
    expect(ok.url).toMatch(new RegExp(`/${sha(SVG)}$`));
    expect((await r.get((await r.url(LOCAL, r.ids.img!)).url)).body.equals(FILES.img!.data)).toBe(true);
  });

  test("asset_url_copies_merged_and_limited: one copy per original at a time, and at most maxCopies at once", async () => {
    const release = gate();
    const opened: string[] = [];
    const r = await rig({ maxCopies: 1, openOriginal: async (p, f) => (opened.push(p), p.endsWith("pic.png") ? hang(await open(p, f), 0, release.wait) : open(p, f)) });
    const a = r.url(LOCAL, r.ids.img!);
    const b = r.url(agentOf("01agentmergeeeeeeeeeeeeeee", "*"), r.ids.img!);
    // Each request reads its snapshot first, and on a loaded host they answer in any order (#984):
    // the SVG is asked only once both PNG requests wait on the copy that holds the slot.
    await until(() => opened.some(ends("pic.png")) && r.urls.pending() === 2);
    const c = r.url(LOCAL, r.ids.svg!);
    await until(() => r.urls.pending() === 3);
    await new Promise((res) => setTimeout(res, 50));
    // The same original is opened once for both; another waits for the one slot.
    expect(opened.filter(ends("pic.png"))).toHaveLength(1);
    expect(opened.filter(ends("logo.svg"))).toHaveLength(0);
    release.open();
    const [ua, ub, uc] = await Promise.all([a, b, c]);
    expect(ua.url).not.toBe(ub.url);
    expect(ua.url.split("/").pop()).toBe(sha(FILES.img!.data));
    expect(ub.url.split("/").pop()).toBe(sha(FILES.img!.data));
    expect((await r.get(ub.url)).body.equals(FILES.img!.data)).toBe(true);
    expect((await r.get(uc.url)).body.equals(SVG)).toBe(true);
    expect(opened.filter(ends("pic.png"))).toHaveLength(1);
  });

  test("asset_url_stage_failure_is_asset_changed: the stage set up first; its failure before the check is the one answer", async () => {
    const logs: string[] = [];
    writeFileSync(join(tmp, "not-a-folder"), "x");
    const opened: string[] = [];
    const r = await rig({ logs, stageDir: join(tmp, "not-a-folder", "asset-urls"), openOriginal: (p, f) => (opened.push(p), open(p, f)) });
    const e = await r.fail(LOCAL, r.ids.img!);
    expect(e.code).toBe("ASSET_CHANGED");
    expect(e.details).toEqual({ asset: r.ids.img });
    expect(opened).toEqual([]);
    expect(logs.join("\n")).toMatch(/stage/);
  });

  // No Windows file name holds a newline (#499).
  test.skipIf(WIN)("asset_url_log_escapes_the_path: a newline in the file's path cannot forge a log line", async () => {
    // Arch D40: a location's path holds no control character; the root's folder may.
    const logs: string[] = [];
    const r = await rig({ logs, dirName: "evil\nFORGED line", files: { img: FILES.img! } });
    rmSync(join(r.dir, FILES.img!.path));
    expect((await r.fail(LOCAL, r.ids.img!)).code).toBe("ASSET_CHANGED");
    expect(logs.length).toBeGreaterThan(0);
    for (const m of logs) expect(m).not.toContain("\n");
    expect(logs.join(" ")).toContain(JSON.stringify(join(r.dir, FILES.img!.path)));
  });

  test("asset_url_mtime_alone_is_the_same_file: fp2 reads no mtime (arch D40)", async () => {
    const opened: string[] = [];
    const r = await rig({ files: { svg: FILES.svg! }, openOriginal: (p, f) => (opened.push(p), open(p, f)) });
    await r.url(LOCAL, r.ids.svg!);
    utimesSync(join(r.dir, FILES.svg!.path), new Date(1_000_000), new Date(1_000_000));
    expect((await r.get((await r.url(LOCAL, r.ids.svg!)).url)).body.equals(SVG)).toBe(true);
    // Plan Task 13 point 4: the moved stat is noticed, so the live copy is not reused; the file is read and checked by content again.
    expect(opened).toHaveLength(2);
  });

  test("asset_url_hung_stat: a stat that hangs is a hung copy too; a retry makes no call", async () => {
    const release = gate();
    const statted: string[] = [];
    // The SVG in another folder: a stuck file's folder is stuck (on the root file system, #218).
    const files = { img: FILES.img!, svg: { ...FILES.svg!, path: "vector/logo.svg" } };
    const timers = manualTimers();
    const r = await rig({ files, copyDeadlineMs: 150, timers, statOriginal: async (p) => (statted.push(p), p.endsWith("pic.png") ? release.wait.then(() => stat(p, { bigint: true })) : stat(p, { bigint: true })) });
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => statted.some(ends("pic.png")));
    timers.advance(150);
    const first = await timedOut;
    expect(first.code).toBe("SERVER_TIMEOUT");
    expect(first.details).toEqual({ asset: r.ids.img, waitedMs: 150 });
    // Refused at once while it hangs: no wait, no call.
    const again = await r.fail(LOCAL, r.ids.img!);
    expect(again.details).toEqual({ asset: r.ids.img, waitedMs: 0 });
    expect(statted.filter(ends("pic.png"))).toHaveLength(1);
    // Another original is served meanwhile (one slot of two is hung).
    expect((await r.get((await r.url(LOCAL, r.ids.svg!)).url)).body.equals(SVG)).toBe(true);
    release.open();
    await until(() => r.originals.running === 0);
    const got = await r.url(LOCAL, r.ids.img!);
    expect((await r.get(got.url)).body.equals(FILES.img!.data)).toBe(true);
  });

  test("asset_url_abandoned_copy_stops: a copy past its deadline in its fstat reads nothing once that call returns, and its place frees", async () => {
    const files = { al1: { ...FILES.img!, path: "graphics/alias1.png" } };
    const fstatGate = gate();
    const timers = manualTimers();
    const reads: string[] = [];
    let fstats = 0;
    const r = await rig({
      files,
      copyDeadlineMs: 150,
      timers,
      maxCopies: 1,
      openOriginal: async (p, f) => {
        const fh = await open(p, f);
        return wrap(fh, {
          read: async (...args: unknown[]) => (reads.push(p), Reflect.apply(fh.read, fh, args) as Promise<unknown>),
          stat: async (...args: unknown[]) => (fstats++, await fstatGate.wait, Reflect.apply(fh.stat, fh, args) as Promise<unknown>),
        });
      },
    });
    // It hangs in its fstat past the deadline; the one place stays held, so the path is refused at once.
    const timedOut = r.fail(LOCAL, r.ids.al1!);
    await until(() => fstats === 1);
    timers.advance(150);
    expect((await timedOut).code).toBe("SERVER_TIMEOUT");
    expect((await r.fail(LOCAL, r.ids.al1!)).details).toEqual({ asset: r.ids.al1, waitedMs: 0 });
    // Its fstat returns: it stops there (nothing read after it was abandoned), and the place is free.
    fstatGate.open();
    await until(() => r.originals.running === 0);
    expect(reads).toEqual([]);
  });

  test("asset_url_errors_per_request: requests sharing a copy each get an error naming their own asset", async () => {
    const files = {
      img: { ...FILES.img!, path: "graphics/pic.png" },
      two: { ...FILES.img!, path: "graphics/pic.png" },
    };
    const held = gate();
    const opened: string[] = [];
    const r = await rig({ files, openOriginal: async (p, f) => (opened.push(p), hang(await open(p, f), 0, held.wait)) });
    expect(r.ids.img).not.toBe(r.ids.two);
    // The file changes (same size, new bytes): both are refused, after one shared copy.
    writeFileSync(join(r.dir, "graphics/pic.png"), bytes(5000, 77));
    const a = r.fail(LOCAL, r.ids.img!);
    await until(() => opened.length === 1);
    const b = r.fail(LOCAL, r.ids.two!);
    await new Promise((res) => setTimeout(res, 50));
    held.open();
    const [ea, eb] = await Promise.all([a, b]);
    expect(opened).toHaveLength(1);
    expect(ea.details).toEqual({ asset: r.ids.img });
    expect(eb.details).toEqual({ asset: r.ids.two });
    expect(JSON.stringify(eb)).not.toContain(`"${r.ids.img}"`);
  });

  test("asset_url_no_slot_leaks: a rejection with undefined, or a log that throws, still answers and frees the slot", async () => {
    const r = await rig({
      maxCopies: 1,
      copyDeadlineMs: 2000,
      openStage: () => Promise.reject(undefined),
      log: () => {
        throw new Error("log broke");
      },
    });
    const staging = await r.fail(LOCAL, r.ids.img!);
    expect(staging.code).toBe("IO_ERROR");
    // A refusal whose log throws.
    writeFileSync(join(r.dir, FILES.svg!.path), Buffer.from(SVG.toString().replace("f00", "0f0")));
    expect((await r.fail(LOCAL, r.ids.svg!)).code).toBe("ASSET_CHANGED");
    // The one slot is free: another copy runs (and fails on the stage, at once).
    const t0 = Date.now();
    expect((await r.fail(LOCAL, r.ids.lut!)).code).toBe("IO_ERROR");
    expect(Date.now() - t0).toBeLessThan(1000);
  });

  test("asset_url_late_original_open: an original opened past the deadline is closed, and a retry works", async () => {
    const late = gate();
    const timers = manualTimers();
    let opens = 0;
    let closes = 0;
    const r = await rig({
      copyDeadlineMs: 100,
      timers,
      openOriginal: async (p, f) => {
        if (p.endsWith("pic.png") && opens++ === 0) await late.wait;
        const fh = await open(p, f);
        return wrap(fh, { close: () => (closes++, fh.close()) });
      },
    });
    // The deadline runs out while the open is held (never before the copy reaches it).
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => opens === 1);
    timers.advance(100);
    expect((await timedOut).code).toBe("SERVER_TIMEOUT");
    late.open();
    await until(() => closes === 1);
    // The late call has returned: its place answers again, and the retry's deadline never runs out.
    await until(() => r.originals.running === 0);
    expect(r.originals.stuck()).toEqual([]);
    const got = await r.url(LOCAL, r.ids.img!);
    expect((await r.get(got.url)).body.equals(FILES.img!.data)).toBe(true);
    expect(opens).toBe(2);
    expect(closes).toBe(2);
  });

  test("asset_url_late_stage_open: a stage opened past the deadline is closed and removed, and a retry works", async () => {
    const late = gate();
    const timers = manualTimers();
    let opens = 0;
    let closes = 0;
    const r = await rig({
      copyDeadlineMs: 100,
      timers,
      openStage: async (p) => {
        if (opens++ === 0) await late.wait;
        const fh = await open(p, "wx+", 0o600);
        return wrap(fh, { close: () => (closes++, fh.close()) });
      },
    });
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => opens === 1);
    timers.advance(100);
    expect((await timedOut).code).toBe("SERVER_TIMEOUT");
    late.open();
    await until(() => closes === 1);
    await until(() => r.originals.running === 0);
    expect(r.originals.stuck()).toEqual([]);
    await until(() => !staged(r).some((n) => n.endsWith(".tmp")));
    const got = await r.url(LOCAL, r.ids.img!);
    expect((await r.get(got.url)).body.equals(FILES.img!.data)).toBe(true);
    expect(closes).toBe(2);
    expect(staged(r)).toEqual([sha(FILES.img!.data)]);
  });

  test("asset_url_mint_throws: a mint that throws answers every request on the copy, and the next mint works", async () => {
    const files = {
      img: { ...FILES.img!, path: "graphics/pic.png" },
      two: { ...FILES.img!, path: "graphics/pic.png" },
    };
    const held = gate();
    const opened: string[] = [];
    const r = await rig({ files, openOriginal: async (p, f) => (opened.push(p), hang(await open(p, f), 0, held.wait)) });
    vi.spyOn(r.tokens, "mintFor").mockImplementationOnce(() => {
      throw new Error("mint broke");
    });
    const a = r.fail(LOCAL, r.ids.img!);
    await until(() => opened.length === 1);
    const b = r.fail(LOCAL, r.ids.two!);
    await new Promise((res) => setTimeout(res, 50));
    held.open();
    const answered = Promise.all([a, b]);
    const [ea, eb] = await Promise.race([answered, new Promise<never>((_, no) => setTimeout(() => no(new Error("left unanswered")), 2000))]);
    expect(ea.code).toBe("IO_ERROR");
    expect(ea.details).toMatchObject({ asset: r.ids.img });
    expect(eb.code).toBe("IO_ERROR");
    expect(eb.details).toMatchObject({ asset: r.ids.two });
    expect((await r.get((await r.url(LOCAL, r.ids.img!)).url)).body.equals(FILES.img!.data)).toBe(true);
  });

  test("asset_url_late_failure_not_logged: a call failing past the deadline logs only the timeout", async () => {
    const late = gate();
    const timers = manualTimers();
    const logs: string[] = [];
    let opens = 0;
    const r = await rig({
      logs,
      copyDeadlineMs: 100,
      timers,
      openOriginal: async (p, f) => {
        if (p.endsWith("pic.png") && opens++ === 0) {
          await late.wait;
          throw Object.assign(new Error("gone"), { code: "ENOENT" });
        }
        return open(p, f);
      },
    });
    const timedOut = r.fail(LOCAL, r.ids.img!);
    await until(() => opens === 1);
    timers.advance(100);
    expect((await timedOut).code).toBe("SERVER_TIMEOUT");
    late.open();
    // Served once the late copy has ended (its failure past the deadline was nobody's answer).
    await until(() => r.originals.running === 0);
    const got = await r.url(LOCAL, r.ids.img!);
    expect(got.url).toMatch(new RegExp(`/${sha(FILES.img!.data)}$`));
    expect(logs).toHaveLength(1);
    expect(logs[0]).toMatch(/not read within 100 ms/);
  });

  test("asset_url_reuse_of_a_gone_copy: a live copy whose staged file is gone is copied again", async () => {
    const opened: string[] = [];
    const r = await rig({ openOriginal: (p, f) => (opened.push(p), open(p, f)) });
    const a = await r.url(LOCAL, r.ids.svg!);
    rmSync(join(r.stage, sha(SVG)));
    const b = await r.url(LOCAL, r.ids.svg!);
    expect(opened.filter(ends("logo.svg"))).toHaveLength(2);
    expect((await r.get(b.url)).body.equals(SVG)).toBe(true);
    expect((await r.get(a.url)).body.equals(SVG)).toBe(true);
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
