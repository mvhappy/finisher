// `media.svgVerdict` (6F Task 10, Decision 16): the verdict of an SVG asset's current bytes for a
// client that rasterises SVG itself. A pass is answered only for a kept pass of exactly the bytes
// the file holds now (verdicts are kept by BLAKE3, 6D Decision 29); a miss starts the server's own
// check of those bytes and answers `checking`; a failed check answers its code. finisherd never parses the
// SVG: it reads and hashes the file (cached by file identity, one file at a time). A check that
// cannot end in a verdict (no worker, the file's fingerprint moved) is a terminal answer, never a
// `checking` forever (review S2).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, constants, copyFileSync, mkdirSync, lstatSync, mkdtempSync, openSync, renameSync, rmSync, statSync, symlinkSync, truncateSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { SvgCheckResult } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { type CheckEngine, type EnsureOutcome, makeSvgChecks, type SvgChecks } from "../src/media/svg-check.ts";
import type { SvgVerdict } from "../src/media/svg-check-verdict.ts";
import { makeSvgVerdicts, ORIGINAL_FLAGS, SVG_OBSERVATIONS_KEPT, SVG_READ_LIMIT, SVG_STAMP_GRANULARITY_MS, type FileId, type SvgVerdictDeps } from "../src/media/svg-verdict.ts";
import { stat as statFile } from "node:fs/promises";
import { OriginalFs } from "../src/media/original-fs.ts";

let dir: string;
beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "fin-svg-verdict-"));
});
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const svg = (fill: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="64" height="32" fill="${fill}"/></svg>`;
/** The test's file hash (the server's is BLAKE3 through fin-node; the rule is what is tested). */
const hashOf = (bytes: string | Uint8Array) => createHash("sha256").update(bytes).digest("hex");

function pass(blake3: string, fingerprint = "fp1:a"): SvgVerdict {
  const result: SvgCheckResult = { fingerprint, blake3, size: { width: 64, height: 32 }, fonts: [], raster: { width: 4096, height: 2048 }, millis: 3 };
  return { ok: true, result };
}

/** A registry over `assets` of `main`, the project's folder `dir`, and checks over `verdicts` (by the bytes' hash). */
/**
 * Schema 9 (arch D40): a fixture asset's `path` as the location the record holds, below the
 * project folder when relative, schema 8's string (a `legacy` root) when absolute.
 */
function located(assets: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(assets).map(([id, a]) => {
      const { path, ...rest } = a as { path?: unknown };
      if (typeof path !== "string") return [id, a];
      return [id, { ...rest, location: { root: { kind: isAbsolute(path) ? "legacy" : "project" }, path } }];
    }),
  );
}

function fixture(given: Record<string, unknown>, verdicts: Map<string, SvgVerdict>, withChecks = true, outcome: EnsureOutcome = { kind: "verdict" }) {
  const assets = located(given);
  const ensured: Array<[string, string, string | undefined]> = [];
  const digested: number[] = [];
  const deps: SvgVerdictDeps = {
    // Its own limiter for originals (#218), every path its own place: a stalled test file is no other test's.
    originals: new OriginalFs({ budget: 8, mounts: () => [] }),
    registry: {
      ensure: () => Effect.void,
      resolveBranch: (_p, b) => (b === "main" ? Effect.succeed("main") : Effect.fail(finError("BRANCH_NOT_FOUND", `no branch ${b}`, { branch: b }))),
      snapshot: () => Effect.succeed({ rev: 1, project: { assets }, generation: { incarnation: "i", n: 0 } }),
      dirOf: () => dir,
    },
    ...(withChecks
      ? {
          checks: tracked<Pick<SvgChecks, "verdict" | "ensure">>({
            verdict: async (blake3) => verdicts.get(blake3),
            ensure: async (fp, path, blake3) => {
              ensured.push([fp, path, blake3]);
              return outcome;
            },
          }),
        }
      : {}),
    digest: (bytes) => {
      digested.push(bytes.length);
      return hashOf(bytes);
    },
  };
  return { deps, ensured, digested };
}

/** One server's service per deps (it keeps hashes and check outcomes between calls). */
const services = new WeakMap<SvgVerdictDeps, ReturnType<typeof makeSvgVerdicts>>();
const serviceOf = (deps: SvgVerdictDeps) => {
  let s = services.get(deps);
  if (s === undefined) services.set(deps, (s = makeSvgVerdicts(deps)));
  return s;
};
const call = (deps: SvgVerdictDeps, asset: string, branch?: string) => serviceOf(deps).answer({ projectId: P, asset, ...(branch === undefined ? {} : { branch }) });
const run = (deps: SvgVerdictDeps, asset: string, branch?: string) => Effect.runPromiseExit(call(deps, asset, branch));
const ok = async (deps: SvgVerdictDeps, asset: string) => {
  const exit = await run(deps, asset);
  if (!Exit.isSuccess(exit)) throw new Error(`refused: ${JSON.stringify(exit.cause)}`);
  return exit.value;
};
const err = (deps: SvgVerdictDeps, asset: string): Promise<FinError> => Effect.runPromise(Effect.flip(call(deps, asset)));
/** The default read's shape, for hooks that wrap it (reads at most `limit + 1` bytes). */
async function readUpToForTest(path: string, limit: number): Promise<Uint8Array> {
  const { readFile } = await import("node:fs/promises");
  const b = await readFile(path);
  if (b.length > limit) throw finError("MEDIA_LIMIT", "too big", { limit: "svgBytes" });
  return new Uint8Array(b);
}
/** What a writer that will not wait meets at `fifo`: `ENXIO` when no reader holds it or waits in its open. */
function writerMeets(fifo: string): string {
  try {
    closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
    return "aReader";
  } catch (e) {
    return String((e as { code?: unknown }).code);
  }
}
const reasonOf = (e: FinError) => [e.code, (e.details as { reason?: string }).reason];
/** Every `ensure` a tracked store has started (the checks a verdict starts run in the background). */
const started = new Set<Promise<unknown>>();
/** `checks` with each `ensure` it starts recorded, for [`settle`]. */
function tracked<C extends Pick<SvgChecks, "verdict" | "ensure">>(checks: C): C {
  const ensure: SvgChecks["ensure"] = (...a) => {
    const running = checks.ensure(...a);
    started.add(running);
    return running;
  };
  return { ...checks, ensure };
}
/**
 * Waits until every tracked background `ensure` has ended and its outcome is kept: the outcome is
 * recorded in promise callbacks of the ended `ensure`, which all run before the next macrotask.
 * Not a fixed sleep: a loaded machine's staging can take longer than any (#398).
 */
const settle = async () => {
  while (started.size > 0) {
    const now = [...started];
    await Promise.allSettled(now);
    for (const p of now) started.delete(p);
  }
  await new Promise((r) => setImmediate(r));
};

describe("media.svgVerdict", () => {
  test("svg_verdict_same_blake3_only", async () => {
    const a = svg("#f00");
    writeFileSync(join(dir, "a.svg"), a);
    writeFileSync(join(dir, "twin.svg"), a);
    const verdicts = new Map<string, SvgVerdict>([[hashOf(a), pass(hashOf(a))]]);
    const assets = {
      a1: { id: "a1", kind: "svg", path: "a.svg", fingerprint: "fp1:a" },
      // The same bytes under another fingerprint: verdicts are kept by the bytes (6D Decision 29).
      a2: { id: "a2", kind: "svg", path: join(dir, "twin.svg"), fingerprint: "fp1:twin" },
    };
    const { deps, ensured } = fixture(assets, verdicts);
    expect(await ok(deps, "a1")).toEqual({ state: "pass", blake3: hashOf(a), raster: { width: 4096, height: 2048 } });
    expect(await ok(deps, "a2")).toEqual({ state: "pass", blake3: hashOf(a), raster: { width: 4096, height: 2048 } });
    expect(ensured).toEqual([]);

    // Other bytes behind the same fingerprint (the fingerprint samples a large file): never the
    // old pass; a check of these bytes starts (a pass of other bytes never stops it).
    const b = svg("#00f");
    // (Hashes are kept by file identity, mtime included: each rewrite gets its own mtime.)
    writeFileSync(join(dir, "a.svg"), b);
    utimesSync(join(dir, "a.svg"), new Date(), new Date(Date.now() + 1_000));
    const changed = await ok(deps, "a1");
    expect(changed).toEqual({ state: "checking", blake3: hashOf(b) });
    expect(ensured).toEqual([["fp1:a", join(dir, "a.svg"), hashOf(b)]]);
    writeFileSync(join(dir, "a.svg"), a);
    utimesSync(join(dir, "a.svg"), new Date(), new Date(Date.now() + 2_000));
    expect((await ok(deps, "a1")).state).toBe("pass");
  });

  test("svg_verdict_starts_check_on_miss", async () => {
    const c = svg("#0f0");
    writeFileSync(join(dir, "c.svg"), c);
    writeFileSync(join(dir, "bad.svg"), svg("#000"));
    const failed: SvgVerdict = { ok: false, error: { code: "SVG_UNSAFE", message: "no", details: { reason: "the SVG has a script", fingerprint: "fp1:bad" } } };
    const verdicts = new Map<string, SvgVerdict>([[hashOf(svg("#000")), failed]]);
    const assets = {
      c1: { id: "c1", kind: "svg", path: "c.svg", fingerprint: "fp1:c" },
      bad: { id: "bad", kind: "svg", path: "bad.svg", fingerprint: "fp1:bad" },
      img: { id: "img", kind: "image", path: "c.svg", fingerprint: "fp1:img" },
      gone: { id: "gone", kind: "svg", path: "missing.svg", fingerprint: "fp1:gone" },
    };
    const { deps, ensured } = fixture(assets, verdicts);
    // A miss: the server's own check of the file is started, the client asks again.
    expect(await ok(deps, "c1")).toEqual({ state: "checking", blake3: hashOf(c) });
    expect(ensured).toEqual([["fp1:c", join(dir, "c.svg"), hashOf(c)]]);
    verdicts.set(hashOf(c), pass(hashOf(c), "fp1:c"));
    expect((await ok(deps, "c1")).state).toBe("pass");
    expect(ensured).toHaveLength(1);
    // A failed check answers its code and starts nothing.
    expect(await ok(deps, "bad")).toEqual({ state: "fail", blake3: hashOf(svg("#000")), code: "SVG_UNSAFE" });
    expect(ensured).toHaveLength(1);
    // Refusals: not an SVG, not there, a file that cannot be read (its path kept out), a branch.
    expect((await err(deps, "img")).code).toBe("ASSET_TYPE_UNSUPPORTED");
    expect((await err(deps, "nope")).code).toBe("ASSET_NOT_FOUND");
    const gone = await err(deps, "gone");
    expect([gone.code, (gone.details as { reason?: string }).reason]).toEqual(["ORIGINALS_MISSING", "notFound"]);
    expect(JSON.stringify(gone)).not.toContain(dir);
    expect((await run(deps, "c1", "other"))._tag).toBe("Failure");
    // A server with no media checks cannot start one: `SVG_UNCHECKED`, not a `checking` forever.
    const none = fixture(assets, new Map(), false);
    expect((await err(none.deps, "c1")).code).toBe("SVG_UNCHECKED");
  });

  test("svg_verdict_terminal_when_no_worker_can_check", async () => {
    writeFileSync(join(dir, "w.svg"), svg("#123"));
    const assets = { w: { id: "w", kind: "svg", path: "w.svg", fingerprint: "fp1:w" } };
    const unavailable: EnsureOutcome = { kind: "unchecked", error: finError("SVG_UNCHECKED", "the SVG could not be checked (workerUnavailable)", { fingerprint: "fp1:w", reason: "workerUnavailable" }) };
    const { deps, ensured } = fixture(assets, new Map(), true, unavailable);
    expect((await ok(deps, "w")).state).toBe("checking");
    await settle();
    // The check ended without a verdict: not `checking` again, but why, and when to ask again.
    const e = await err(deps, "w");
    expect([e.code, (e.details as { reason?: string }).reason, (e.details as { retryable?: boolean }).retryable]).toEqual(["SVG_UNCHECKED", "workerUnavailable", true]);
    expect((e.details as { retryAfterMs?: number }).retryAfterMs).toBeGreaterThan(0);
    expect(ensured).toHaveLength(1);
  });

  test("svg_verdict_fingerprint_drift_is_asset_changed", async () => {
    writeFileSync(join(dir, "d.svg"), svg("#456"));
    const assets = { d: { id: "d", kind: "svg", path: "d.svg", fingerprint: "fp1:d" } };
    const { deps } = fixture(assets, new Map(), true, { kind: "changed" });
    expect((await ok(deps, "d")).state).toBe("checking");
    await settle();
    expect(await ok(deps, "d")).toMatchObject({ state: "fail", code: "ASSET_CHANGED" });
  });

  test("svg_verdict_production_checks_terminal", async () => {
    // The production wiring always has a `SvgChecks` (`SvgChecksTag`): without server data it
    // is the no-op store; with server data but no engine, a check cannot run; a staged file whose
    // fingerprint is not the snapshot's has drifted. Each ends, none is `checking` forever.
    writeFileSync(join(dir, "p.svg"), svg("#789"));
    const assets = { p: { id: "p", kind: "svg", path: "p.svg", fingerprint: "fp1:p" } };
    const registry = fixture(assets, new Map()).deps.registry;
    const digest = (b: Uint8Array) => hashOf(b);
    for (const checks of [makeSvgChecks({}), makeSvgChecks({ serverData: mkdtempSync(join(dir, "sd-")), stage: async (from, to) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: "fp1:p" })) })].map(tracked)) {
      const deps: SvgVerdictDeps = { registry, checks, digest };
      expect((await ok(deps, "p")).state).toBe("checking");
      await settle();
      const e = await err(deps, "p");
      expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["SVG_UNCHECKED", "workerUnavailable"]);
    }
    const drifted = tracked(makeSvgChecks({ serverData: mkdtempSync(join(dir, "sd-")), stage: async (from, to) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: "fp1:other" })) }));
    const deps: SvgVerdictDeps = { registry, checks: drifted, digest };
    expect((await ok(deps, "p")).state).toBe("checking");
    await settle();
    expect(await ok(deps, "p")).toMatchObject({ state: "fail", code: "ASSET_CHANGED" });
  });

  test("svg_verdict_hash_cached_by_file_identity", async () => {
    const path = join(dir, "h.svg");
    writeFileSync(path, svg("#abc"));
    const verdicts = new Map<string, SvgVerdict>([[hashOf(svg("#abc")), pass(hashOf(svg("#abc")), "fp1:h")]]);
    const fixed = fixture({ h: { id: "h", kind: "svg", path: "h.svg", fingerprint: "fp1:h" } }, verdicts);
    const digested = fixed.digested;
    // The file settled long ago (a hash of a file stamped this lately is not kept: the racy rule),
    // and its identity is kept once it has been seen unchanged past the granularity (#600).
    let mono = 0;
    const deps: SvgVerdictDeps = { ...fixed.deps, now: () => Date.now() + 60_000, monotonic: () => mono };
    expect((await ok(deps, "h")).state).toBe("pass");
    mono += SVG_STAMP_GRANULARITY_MS + 1;
    expect((await ok(deps, "h")).state).toBe("pass");
    expect((await ok(deps, "h")).state).toBe("pass");
    expect((await ok(deps, "h")).state).toBe("pass");
    expect(digested).toHaveLength(2);
    // New bytes (another size and mtime): hashed again, and checked.
    writeFileSync(path, svg("#abcdef"));
    utimesSync(path, new Date(), new Date(Date.now() + 5_000));
    expect(await ok(deps, "h")).toEqual({ state: "checking", blake3: hashOf(svg("#abcdef")) });
    expect(digested).toHaveLength(3);
  });

  test("svg_verdict_racy_stamp_is_hashed_again", async () => {
    // A file system with coarse stamps (FAT's 2 s, exFAT's 10 ms, a kernel tick): a same-size
    // rewrite in the tick of the stamp keeps the file's identity. Its hash is trusted only once the
    // stamp is older than [`SVG_STAMP_GRANULARITY_MS`] when the read starts (git's racy-index rule;
    // #277), so the rewrite's bytes are hashed, never the old bytes' BLAKE3 answered.
    let clock = 1_700_000_000_000;
    const stamp = BigInt(clock) * 1_000_000n;
    const id = { dev: 1n, ino: 77n, size: BigInt(svg("#aaaaaa").length), mtimeNs: stamp, ctimeNs: stamp };
    let bytes = svg("#aaaaaa");
    const { deps, digested } = fixture({ r: { id: "r", kind: "svg", path: "racy.svg", fingerprint: "fp1:r" } }, new Map());
    let mono = 0;
    const hooked: SvgVerdictDeps = { ...deps, now: () => clock, monotonic: () => mono, fs: { stat: async () => id, read: async () => new TextEncoder().encode(bytes) } };
    expect(await ok(hooked, "r")).toEqual({ state: "checking", blake3: hashOf(svg("#aaaaaa")) });
    bytes = svg("#bbbbbb");
    expect(await ok(hooked, "r")).toEqual({ state: "checking", blake3: hashOf(svg("#bbbbbb")) });
    expect(digested).toHaveLength(2);
    // Past the granularity the stamp would have moved with any rewrite: the hash is kept and trusted.
    clock += SVG_STAMP_GRANULARITY_MS + 1;
    mono += SVG_STAMP_GRANULARITY_MS + 1;
    expect((await ok(hooked, "r")).blake3).toBe(hashOf(svg("#bbbbbb")));
    expect((await ok(hooked, "r")).blake3).toBe(hashOf(svg("#bbbbbb")));
    expect(digested).toHaveLength(3);
  });

  /** A fake file `stamped.svg` with the stamp `stampNs` (both mtime and ctime), on clocks the test moves (#600). */
  function stampedFile(stampNs: bigint, wall: number) {
    const clocks = { wall, mono: 0 };
    let bytes = svg("#c0c0c0");
    const { deps, digested } = fixture({ st: { id: "st", kind: "svg", path: "stamped.svg", fingerprint: "fp1:st" } }, new Map());
    const hooked: SvgVerdictDeps = {
      ...deps,
      now: () => clocks.wall,
      monotonic: () => clocks.mono,
      fs: {
        stat: async () => ({ dev: 1n, ino: 900n, size: BigInt(bytes.length), mtimeNs: stampNs, ctimeNs: stampNs }),
        read: async () => new TextEncoder().encode(bytes),
      },
    };
    return {
      clocks,
      deps: hooked,
      digested,
      rewrite: (b: string) => (bytes = b),
      poll: async () => (await ok(hooked, "st")).blake3,
    };
  }
  const G = SVG_STAMP_GRANULARITY_MS;
  const WALL = 1_700_000_000_000;

  test("svg_verdict_racy_rule_exact_boundary", async () => {
    // The wall-clock rule: a stamp exactly the granularity old is still racy; a nanosecond older is not.
    const at = stampedFile(BigInt(WALL - G) * 1_000_000n, WALL);
    await at.poll();
    at.clocks.mono = G + 1;
    await at.poll();
    await at.poll();
    expect(at.digested).toHaveLength(3);
    const past = stampedFile(BigInt(WALL - G) * 1_000_000n - 1n, WALL);
    await past.poll();
    past.clocks.mono = G + 1;
    await past.poll();
    await past.poll();
    expect(past.digested).toHaveLength(2);
    // The monotonic rule: seen unchanged for just under the granularity, not kept; just over, kept.
    const mono = stampedFile(BigInt(WALL - 60_000) * 1_000_000n, WALL);
    await mono.poll();
    mono.clocks.mono = G - 0.001;
    await mono.poll();
    expect(mono.digested).toHaveLength(2);
    mono.clocks.mono = G + 0.001;
    await mono.poll();
    await mono.poll();
    expect(mono.digested).toHaveLength(3);
  });

  test("svg_verdict_clock_step_does_not_settle_a_racy_file", async () => {
    // A forward step of the host's clock (NTP) makes a stamp look old; the file was seen for less
    // than the granularity, so a rewrite in its stamp's tick can still be on the way: not kept.
    const f = stampedFile(BigInt(WALL) * 1_000_000n, WALL);
    expect(await f.poll()).toBe(hashOf(svg("#c0c0c0")));
    f.clocks.wall += 3_600_000;
    f.clocks.mono += 100;
    expect(await f.poll()).toBe(hashOf(svg("#c0c0c0")));
    // A same-size rewrite in the stamp's tick (same identity): its bytes are answered, not the old hash.
    f.rewrite(svg("#c1c1c1"));
    f.clocks.mono += 100;
    expect(await f.poll()).toBe(hashOf(svg("#c1c1c1")));
    expect(f.digested).toHaveLength(3);
    // Seen unchanged past the granularity: kept.
    f.clocks.mono += G;
    expect(await f.poll()).toBe(hashOf(svg("#c1c1c1")));
    expect(await f.poll()).toBe(hashOf(svg("#c1c1c1")));
    expect(f.digested).toHaveLength(4);
  });

  test("svg_verdict_future_stamp_settles_on_the_monotonic_clock", async () => {
    // A file stamped ahead of this host's clock (`touch -d`, an extracted archive, a file server
    // ahead): hashed once more, then served from the cache once seen unchanged past the granularity,
    // not re-read on every poll until that date.
    const f = stampedFile(BigInt(WALL + 86_400_000) * 1_000_000n, WALL);
    await f.poll();
    f.clocks.mono = G / 2;
    await f.poll();
    expect(f.digested).toHaveLength(2);
    f.clocks.mono = G + 1;
    await f.poll();
    for (let i = 0; i < 5; i++) await f.poll();
    expect(f.digested).toHaveLength(3);
  });

  test("svg_verdict_observations_are_bounded", async () => {
    // Identities seen but not yet settled are bounded (oldest out first): one pushed out is seen
    // afresh, so its hash is not kept on the strength of a forgotten observation.
    const assets: Record<string, unknown> = { st: { id: "st", kind: "svg", path: "stamped.svg", fingerprint: "fp1:st" } };
    for (let i = 0; i <= SVG_OBSERVATIONS_KEPT; i++) assets[`o${i}`] = { id: `o${i}`, kind: "svg", path: `o${i}.svg`, fingerprint: `fp1:o${i}` };
    const f = stampedFile(BigInt(WALL - 60_000) * 1_000_000n, WALL);
    const { deps } = fixture(assets, new Map());
    // Each other file's stat is a new identity (one observation per poll).
    let ino = 1n;
    const stat = f.deps.fs?.stat as (p: string) => Promise<FileId>;
    const d: SvgVerdictDeps = { ...f.deps, registry: deps.registry, fs: { ...f.deps.fs, stat: async (p) => ({ ...(await stat(p)), ...(p.endsWith("stamped.svg") ? {} : { ino: ino++ }) }) } };
    await ok(d, "st");
    for (let i = 0; i <= SVG_OBSERVATIONS_KEPT; i++) await ok(d, `o${i}`);
    f.clocks.mono = G + 1;
    const before = f.digested.length;
    await ok(d, "st");
    await ok(d, "st");
    // Seen afresh at the first poll (not kept), seen past the granularity only later.
    expect(f.digested.length - before).toBe(2);
  });

  test("svg_verdict_default_digest_is_blake3", async () => {
    // What production runs (no digest given: fin-node's BLAKE3): the BLAKE3 test vector of "abc"
    // passes its verdict; a file past the read limit is `MEDIA_LIMIT {limit: svgBytes}`.
    const vector = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";
    writeFileSync(join(dir, "abc.svg"), "abc");
    const big = join(dir, "big.svg");
    writeFileSync(big, "");
    truncateSync(big, SVG_READ_LIMIT + 1);
    const verdicts = new Map<string, SvgVerdict>([[vector, pass(vector, "fp1:abc")]]);
    const { deps } = fixture({ abc: { id: "abc", kind: "svg", path: "abc.svg", fingerprint: "fp1:abc" }, big: { id: "big", kind: "svg", path: "big.svg", fingerprint: "fp1:big" } }, verdicts);
    const real: SvgVerdictDeps = { registry: deps.registry, ...(deps.checks === undefined ? {} : { checks: deps.checks }) };
    expect(await ok(real, "abc")).toEqual({ state: "pass", blake3: vector, raster: { width: 4096, height: 2048 } });
    expect(await err(real, "big")).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "svgBytes" } });
  });

  test("svg_verdict_concurrent_polls_hash_once", async () => {
    writeFileSync(join(dir, "c4.svg"), svg("#c4c4c4"));
    const verdicts = new Map<string, SvgVerdict>([[hashOf(svg("#c4c4c4")), pass(hashOf(svg("#c4c4c4")), "fp1:c4")]]);
    const { deps, digested } = fixture({ c4: { id: "c4", kind: "svg", path: "c4.svg", fingerprint: "fp1:c4" } }, verdicts);
    const answers = await Promise.all([ok(deps, "c4"), ok(deps, "c4"), ok(deps, "c4"), ok(deps, "c4")]);
    expect(answers.map((a) => a.state)).toEqual(["pass", "pass", "pass", "pass"]);
    expect(digested).toHaveLength(1);
  });

  test("svg_verdict_stalled_read_frees_the_queue", async () => {
    // A read that never ends (NFS, FUSE, a FIFO swapped in) fails its own request at the read
    // deadline and holds up no other file's verdict. In a folder of its own: the limiter for
    // originals (#218) takes a stuck file's folder as stuck (on the root file system), so a sibling
    // would be refused at once.
    mkdirSync(join(dir, "stalled"), { recursive: true });
    writeFileSync(join(dir, "stalled", "stall.svg"), svg("#5a5a5a"));
    writeFileSync(join(dir, "fine.svg"), svg("#f1f1f1"));
    const verdicts = new Map<string, SvgVerdict>([
      [hashOf(svg("#5a5a5a")), pass(hashOf(svg("#5a5a5a")), "fp1:stall")],
      [hashOf(svg("#f1f1f1")), pass(hashOf(svg("#f1f1f1")), "fp1:fine")],
    ]);
    const { deps } = fixture({ stall: { id: "stall", kind: "svg", path: "stalled/stall.svg", fingerprint: "fp1:stall" }, fine: { id: "fine", kind: "svg", path: "fine.svg", fingerprint: "fp1:fine" } }, verdicts);
    const hooked = { ...deps, readDeadlineMs: 200, fs: { read: (path: string, limit: number) => (path.endsWith("stall.svg") ? new Promise<Uint8Array>(() => {}) : readUpToForTest(path, limit)) } } as SvgVerdictDeps;
    const stalled = err(hooked, "stall");
    const started = Date.now();
    expect((await ok(hooked, "fine")).state).toBe("pass");
    const e = await stalled;
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["ORIGINALS_MISSING", "timeout"]);
    expect(Date.now() - started).toBeLessThan(5_000);
    // And the queue is free afterwards.
    writeFileSync(join(dir, "fine.svg"), svg("#f2f2f2"));
    utimesSync(join(dir, "fine.svg"), new Date(), new Date(Date.now() + 3_000));
    expect((await ok(hooked, "fine")).state).toBe("checking");
  });

  test("svg_verdict_read_limit_holds_when_the_file_grows", async () => {
    // The stat said 10 bytes; the file holds 300 by the time it is read: at most limit + 1 bytes
    // are read, and more is `MEDIA_LIMIT`.
    writeFileSync(join(dir, "grow.svg"), "x".repeat(300));
    const { deps } = fixture({ grow: { id: "grow", kind: "svg", path: "grow.svg", fingerprint: "fp1:grow" } }, new Map());
    const hooked = {
      ...deps,
      readLimit: 100,
      fs: { stat: async (path: string) => ({ ...(await statFile(path, { bigint: true })), size: 10n }) },
    } as SvgVerdictDeps;
    expect(await err(hooked, "grow")).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "svgBytes" } });
  });

  test("svg_verdict_changed_is_per_path", async () => {
    // Two assets with one fingerprint in two files: the drift of one file is not the other's.
    writeFileSync(join(dir, "s1.svg"), svg("#111"));
    writeFileSync(join(dir, "s2.svg"), svg("#111"));
    const assets = { a1: { id: "a1", kind: "svg", path: "s1.svg", fingerprint: "fp1:s" }, a2: { id: "a2", kind: "svg", path: "s2.svg", fingerprint: "fp1:s" } };
    const { deps, ensured } = fixture(assets, new Map());
    const checks = tracked({
      verdict: async () => undefined,
      ensure: async (fp: string, path: string, blake3?: string): Promise<EnsureOutcome> => {
        ensured.push([fp, path, blake3]);
        return path.endsWith("s1.svg") ? { kind: "changed" } : { kind: "unchecked", error: finError("SVG_UNCHECKED", "no", { fingerprint: fp, reason: "workerUnavailable" }) };
      },
    });
    const d: SvgVerdictDeps = { ...deps, checks };
    expect((await ok(d, "a1")).state).toBe("checking");
    await settle();
    expect(await ok(d, "a1")).toMatchObject({ state: "fail", code: "ASSET_CHANGED" });
    expect((await ok(d, "a2")).state).toBe("checking");
    await settle();
    expect((await err(d, "a2")).code).toBe("SVG_UNCHECKED");
    expect(ensured.map(([, p]) => p.endsWith("s2.svg"))).toEqual([false, true]);
  });

  test("svg_check_ensure_keyed_by_path", async () => {
    // svg-check's own `ensure`: one fingerprint at two paths is two stagings, not one shared answer.
    writeFileSync(join(dir, "k1.svg"), svg("#222"));
    writeFileSync(join(dir, "k2.svg"), svg("#222"));
    const checks = makeSvgChecks({ serverData: mkdtempSync(join(dir, "sd-")), stage: async (from, to) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: from.endsWith("k2.svg") ? "fp1:k" : "fp1:moved" })) });
    const [one, two] = await Promise.all([checks.ensure("fp1:k", join(dir, "k1.svg")), checks.ensure("fp1:k", join(dir, "k2.svg"))]);
    expect(one.kind).toBe("changed");
    expect(two).toMatchObject({ kind: "unchecked", error: { code: "SVG_UNCHECKED", details: { reason: "workerUnavailable" } } });
  });

  test.skipIf(process.platform === "win32")("svg_check_ensure_with_blake3_stages_a_regular_file_only", async () => {
    // svg-check's own `ensure` given the caller's BLAKE3 (`media.svgVerdict`): a link or a FIFO
    // swapped in after the caller's hash is never staged (6D's lstat rule, as the look's hash in
    // place; #277): the file is not the bytes hashed, `changed`.
    writeFileSync(join(dir, "real.svg"), svg("#303030"));
    symlinkSync(join(dir, "real.svg"), join(dir, "linked.svg"));
    execFileSync("mkfifo", [join(dir, "piped.svg")]);
    const staged: string[] = [];
    const checks = makeSvgChecks({
      serverData: mkdtempSync(join(dir, "sd-")),
      // The fake never blocks on what it was handed (a FIFO would hang `copyFileSync`, #600): a
      // non-regular file is recorded as staged (failing the assertions below) and refused.
      stage: async (from, to) => {
        staged.push(from);
        if (!statSync(from).isFile()) throw new Error(`staged a non-regular file: ${from}`);
        copyFileSync(from, to);
        return JSON.stringify({ kind: "svg", fingerprint: "fp1:l" });
      },
    });
    const blake3 = hashOf(svg("#303030"));
    expect(await checks.ensure("fp1:l", join(dir, "linked.svg"), blake3)).toEqual({ kind: "changed" });
    expect(await checks.ensure("fp1:l", join(dir, "piped.svg"), blake3)).toEqual({ kind: "changed" });
    expect(staged).toEqual([]);
    // A regular file is staged as before (no engine here: unchecked).
    expect((await checks.ensure("fp1:l", join(dir, "real.svg"), blake3)).kind).toBe("unchecked");
    expect(staged).toEqual([join(dir, "real.svg")]);
  });

  test("svg_verdict_unchecked_keeps_the_cause", async () => {
    writeFileSync(join(dir, "t.svg"), svg("#333"));
    const timeout: EnsureOutcome = { kind: "unchecked", error: finError("SVG_UNCHECKED", "the SVG could not be checked (timeout)", { fingerprint: "fp1:t", reason: "timeout", cause: "WAIT_TIMEOUT" }) };
    const { deps } = fixture({ t: { id: "t", kind: "svg", path: "t.svg", fingerprint: "fp1:t" } }, new Map(), true, timeout);
    expect((await ok(deps, "t")).state).toBe("checking");
    await settle();
    expect((await err(deps, "t")).details).toMatchObject({ reason: "timeout", cause: "WAIT_TIMEOUT", retryable: true });
  });

  test.skipIf(process.platform === "win32")("svg_verdict_never_opens_a_fifo_or_follows_a_link", async () => {
    // As 6D's look (`svg-check.ts`): a link, a FIFO or a device is never opened. A FIFO's open
    // would hold a pool thread past the read deadline (that frees the queue, not the thread), and a
    // link would be hashed at its target outside the project. Both are refused at once, unread.
    const fifo = join(dir, "pipe.svg");
    execFileSync("mkfifo", [fifo]);
    const outside = mkdtempSync(join(tmpdir(), "fin-svg-outside-"));
    writeFileSync(join(outside, "target.svg"), svg("#0a0"));
    symlinkSync(join(outside, "target.svg"), join(dir, "link.svg"));
    const verdicts = new Map<string, SvgVerdict>([[hashOf(svg("#0a0")), pass(hashOf(svg("#0a0")), "fp1:link")]]);
    const assets = { pipe: { id: "pipe", kind: "svg", path: "pipe.svg", fingerprint: "fp1:pipe" }, link: { id: "link", kind: "svg", path: "link.svg", fingerprint: "fp1:link" } };
    const { deps, digested, ensured } = fixture(assets, verdicts);
    const d: SvgVerdictDeps = { ...deps, readDeadlineMs: 1_500 };
    try {
      const started = Date.now();
      expect(reasonOf(await err(d, "pipe"))).toEqual(["ORIGINALS_MISSING", "io"]);
      expect(Date.now() - started).toBeLessThan(1_000);
      expect(writerMeets(fifo)).toBe("ENXIO");
      expect(reasonOf(await err(d, "link"))).toEqual(["ORIGINALS_MISSING", "io"]);
      expect(digested).toEqual([]);
      expect(ensured).toEqual([]);
    } finally {
      // Frees a pool thread a failing run left waiting in the FIFO's open.
      writerMeets(fifo);
      rmSync(outside, { recursive: true, force: true });
    }
  });

  test.skipIf(process.platform === "win32")("svg_verdict_fifo_swapped_in_after_the_stat_is_refused", async () => {
    // The stat saw a regular file; a FIFO is there by the open: the open does not wait for a
    // writer, the handle's own stat refuses it, and the handle is closed.
    const fifo = join(dir, "swap.svg");
    execFileSync("mkfifo", [fifo]);
    const { deps, digested } = fixture({ swap: { id: "swap", kind: "svg", path: "swap.svg", fingerprint: "fp1:swap" } }, new Map());
    const ident = lstatSync(fifo, { bigint: true });
    const hooked: SvgVerdictDeps = { ...deps, readDeadlineMs: 1_500, fs: { stat: async () => ({ dev: ident.dev, ino: ident.ino, size: 10n, mtimeNs: ident.mtimeNs, ctimeNs: ident.ctimeNs }) } };
    try {
      const started = Date.now();
      expect(reasonOf(await err(hooked, "swap"))).toEqual(["ORIGINALS_MISSING", "io"]);
      expect(Date.now() - started).toBeLessThan(1_000);
      expect(writerMeets(fifo)).toBe("ENXIO");
      expect(digested).toEqual([]);
    } finally {
      writerMeets(fifo);
    }
  });

  test.skipIf(process.platform === "win32")("svg_verdict_swap_between_the_lstat_and_the_open_is_refused", async () => {
    // The real `lstat` saw a regular file; by the open a link to an outside file, or another
    // regular file, is there (the lstat-to-open window, #600): `O_NOFOLLOW` refuses the link, the
    // handle's own stat the other file. Nothing is hashed.
    const outside = mkdtempSync(join(tmpdir(), "fin-svg-outside-"));
    writeFileSync(join(outside, "target.svg"), svg("#0b0b0b"));
    const path = join(dir, "swapped.svg");
    const { deps, digested } = fixture({ sw: { id: "sw", kind: "svg", path: "swapped.svg", fingerprint: "fp1:sw" } }, new Map());
    // The swap runs after the read's own lstat (the second: the first is the poll's cache lookup).
    let swapIn: () => void = () => {};
    let stats = 0;
    let swaps = 0;
    const hooked: SvgVerdictDeps = {
      ...deps,
      fs: {
        stat: async (p: string) => {
          const st = lstatSync(p, { bigint: true });
          if (!st.isFile()) throw Object.assign(new Error("not a regular file"), { code: "ENOTREG" });
          if (++stats === 2) (swapIn(), swaps++);
          return st;
        },
      },
    };
    try {
      writeFileSync(path, svg("#0c0c0c"));
      swapIn = () => {
        symlinkSync(join(outside, "target.svg"), `${path}.link`);
        renameSync(`${path}.link`, path);
      };
      expect(reasonOf(await err(hooked, "sw"))).toEqual(["ORIGINALS_MISSING", "io"]);
      // The swap ran, between the read's lstat and its open (a moved stat order would skip it).
      expect(swaps).toBe(1);
      rmSync(path);
      writeFileSync(path, svg("#0d0d0d"));
      stats = 0;
      swapIn = () => {
        writeFileSync(`${path}.new`, svg("#0e0e0e"));
        renameSync(`${path}.new`, path);
      };
      expect(reasonOf(await err(hooked, "sw"))).toEqual(["ORIGINALS_MISSING", "io"]);
      expect(swaps).toBe(2);
      expect(digested).toEqual([]);
    } finally {
      rmSync(outside, { recursive: true, force: true });
    }
  });

  test.skipIf(process.platform === "win32")("svg_verdict_original_open_flags", () => {
    // The open never follows a link, never waits on a FIFO, and never makes a terminal swapped in
    // after the lstat the daemon's controlling one (as fin-probe's `open.rs`; #277).
    for (const flag of [constants.O_NOFOLLOW, constants.O_NONBLOCK, constants.O_NOCTTY]) expect(ORIGINAL_FLAGS & flag).toBe(flag);
    expect(ORIGINAL_FLAGS & (constants.O_WRONLY | constants.O_RDWR)).toBe(0);
  });

  test("svg_verdict_failure_is_only_the_bytes_own", async () => {
    // A failed check carries no BLAKE3: one that ended with a failure not kept under these bytes'
    // (the file changed while it was staged) is never theirs. Only their own kept failure answers.
    writeFileSync(join(dir, "o2.svg"), svg("#020202"));
    const failed: SvgVerdict = { ok: false, error: { code: "SVG_UNSAFE", message: "no", details: { reason: "the SVG has a script", fingerprint: "fp1:o2" } } };
    const { deps, ensured } = fixture({ o2: { id: "o2", kind: "svg", path: "o2.svg", fingerprint: "fp1:o2" } }, new Map(), true, { kind: "verdict", verdict: failed });
    expect((await ok(deps, "o2")).state).toBe("checking");
    await settle();
    expect(await ok(deps, "o2")).toEqual({ state: "checking", blake3: hashOf(svg("#020202")) });
    expect(ensured).toHaveLength(2);
  });

  test("svg_verdict_pass_of_other_bytes_is_asset_changed", async () => {
    // svg-check's own `ensure`: the file changed while it was staged (same fingerprint, other
    // bytes), so the check passed the staged bytes, not the ones hashed here: `ASSET_CHANGED`.
    writeFileSync(join(dir, "o3.svg"), svg("#030303"));
    const staged = svg("#3a3a3a");
    let submitted = "";
    const engine = {
      submit: (_owner: unknown, spec: { params: { blake3: string } }) => {
        submitted = spec.params.blake3;
        return Effect.succeed({ id: "j-o3" });
      },
      wait: () =>
        Effect.succeed([
          { id: "j-o3", state: "succeeded", result: { fingerprint: "fp1:o3", blake3: submitted, size: { width: 64, height: 32 }, fonts: [], raster: { width: 64, height: 32 }, millis: 1 } },
        ]),
    } as unknown as CheckEngine;
    const checks = makeSvgChecks({
      serverData: mkdtempSync(join(dir, "sd-")),
      engine: () => engine,
      stage: async (_from, to) => (writeFileSync(to, staged), JSON.stringify({ kind: "svg", fingerprint: "fp1:o3" })),
    });
    const { deps } = fixture({ o3: { id: "o3", kind: "svg", path: "o3.svg", fingerprint: "fp1:o3" } }, new Map());
    // The production digest (BLAKE3), the one the check keys the staged bytes by.
    const real: SvgVerdictDeps = { registry: deps.registry, checks: tracked(checks) };
    const first = await ok(real, "o3");
    expect(first.state).toBe("checking");
    let next = first;
    for (let i = 0; i < 100 && next.state === "checking"; i++) {
      await settle();
      next = await ok(real, "o3");
    }
    expect(next).toEqual({ state: "fail", blake3: first.blake3, code: "ASSET_CHANGED" });
    expect(submitted).not.toBe(first.blake3);
    expect((await checks.verdict(submitted))?.ok).toBe(true);
  });

  // #275: the client's raster converts with no faces (fin-wasm's `rasterSvg`), so its answer is
  // the faceless verdict of the bytes: a pass kept only for pinned faces is never answered, and
  // the check started is the faceless one.
  test("svg_verdict_answers_the_faceless_verdict_only", async () => {
    writeFileSync(join(dir, "fc.svg"), svg("#f0c"));
    const submitted: Array<Record<string, unknown>> = [];
    const engine = {
      submit: (_owner: unknown, spec: { params: { blake3: string; faces?: unknown } }) => {
        submitted.push(spec.params);
        return Effect.succeed({ id: `j-fc${submitted.length}` });
      },
      wait: () => {
        const p = submitted.at(-1) as { blake3: string; faces?: unknown };
        const result = { fingerprint: "fp1:fc", blake3: p.blake3, size: { width: 64, height: 32 }, fonts: ["Test Sans"], raster: { width: 4096, height: 2048 }, ...(p.faces === undefined ? {} : { faces: p.faces }), millis: 1 };
        return Effect.succeed([{ id: `j-fc${submitted.length}`, state: "succeeded", result }]);
      },
    } as unknown as CheckEngine;
    const checks = makeSvgChecks({
      serverData: mkdtempSync(join(dir, "sd-")),
      engine: () => engine,
      stage: async (from, to) => (copyFileSync(from, to), JSON.stringify({ kind: "svg", fingerprint: "fp1:fc" })),
    });
    const faces = [{ sha256: "a".repeat(64), face: 0, path: "/fonts/a.ttf" }];
    await Effect.runPromise(checks.check("fp1:fc", join(dir, "fc.svg"), faces));
    expect(submitted).toHaveLength(1);
    const { deps } = fixture({ fc: { id: "fc", kind: "svg", path: "fc.svg", fingerprint: "fp1:fc" } }, new Map());
    const real: SvgVerdictDeps = { registry: deps.registry, checks: tracked(checks) };
    const first = await ok(real, "fc");
    expect(first.state).toBe("checking");
    let next = first;
    for (let i = 0; i < 100 && next.state === "checking"; i++) {
      await settle();
      next = await ok(real, "fc");
    }
    expect(next).toEqual({ state: "pass", blake3: first.blake3, raster: { width: 4096, height: 2048 } });
    expect(submitted.at(-1)).toEqual({ fingerprint: "fp1:fc", blake3: first.blake3 });
  });
});
