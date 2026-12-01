// Fixtures for the media kinds (6A plan Task 12): an AV1 clip written by `fin-codecs`'
// `make_fixture` example (no media file is committed), and a project over it.
import { execFileSync } from "node:child_process";
import { closeSync, copyFileSync, existsSync, mkdirSync, openSync, readSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, sep } from "node:path";
import { type AssetLocation, SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, Engine } from "@finisher/fin-node";
import type { Roots } from "../../src/media/roots.ts";
import { debugBin } from "./debug-bin.ts";
import { Tag } from "./tagged-ids.ts";

/** The built `make_fixture` example (`support/fresh-bins.ts` builds it before the run; land-check and CI build it up front). */
export const fixtureWriter = (): string => debugBin("examples/make_fixture");

/**
 * Writes a 160×90 AV1 pattern clip of `frames` frames at 30 fps to `out`, with the prebuilt
 * `make_fixture` example: a test never runs cargo (its lock can be held past any timeout, #1034).
 */
export function makeAv1Fixture(out: string, frames = 12, size = "160x90"): void {
  const writer = fixtureWriter();
  if (!existsSync(writer)) {
    throw new Error(`${writer} is missing: vitest's global setup (support/fresh-bins.ts) builds it, and CI=true runs build it first: cargo build -p fin-codecs --features testing --example make_fixture`);
  }
  mkdirSync(dirname(out), { recursive: true });
  execFileSync(writer, [out, "--frames", String(frames), "--size", size, "--rate", "30"], { stdio: ["ignore", "ignore", "inherit"], timeout: 600_000 });
}

/**
 * `fin_probe`'s fast fingerprint of the file at `path` (schema 9's `fp2:` + BLAKE3 of its size,
 * then the whole file under 192 KiB, else 64 KiB at its start, middle and end). A manifest grants
 * an original below a library or linked folder only when this matches the model's (6E Task 7b
 * re-check; arch D40).
 */
export function fastFingerprint(path: string): string {
  const st = statSync(path, { bigint: true });
  const size = Number(st.size);
  const head = Buffer.alloc(8);
  head.writeBigUInt64LE(st.size, 0);
  const sample = 64 * 1024;
  const spans: [number, number][] = size < 3 * sample ? [[0, size]] : [0, Math.floor(size / 2) - sample / 2, size - sample].map((o) => [o, sample]);
  const fd = openSync(path, "r");
  try {
    const parts = spans.map(([at, n]) => {
      const b = Buffer.alloc(n);
      readSync(fd, b, 0, n, at);
      return b;
    });
    return `fp2:${blake3Hex(Buffer.concat([head, ...parts]))}`;
  } finally {
    closeSync(fd);
  }
}

/**
 * `file` copied into the project folder `dir` (`<dir>/media/<name>`, when it exists) and its
 * stored path there, relative. An original inside the project is granted without a fingerprint
 * match (6E Task 7b re-check), so a fixture's made-up fingerprint, or a `test-*` fingerprint
 * that drives the test worker, still runs; an absolute one needs its own (`fastFingerprint`).
 */
export function inProject(dir: string, file: string): string {
  const name = basename(file);
  if (existsSync(file)) {
    mkdirSync(join(dir, "media"), { recursive: true });
    copyFileSync(file, join(dir, "media", name));
  }
  return `media/${name}`;
}

/** A made-up `fp2` fingerprint named by `seed` (a file a fixture never reads by content). */
export const fakeFp2 = (seed: string): string => `fp2:${blake3Hex(Buffer.from(seed))}`;
/** The faults a test build of the worker reads from a fingerprint (`crates/fin-workers/src/media/fp_faults.rs`). */
const FAULT_CODES = { slow: "01", crash: "02", crashOnce: "03", crashAck: "04", crashAlways: "05", crashAfter: "06" } as const;
/**
 * A made-up `fp2` fingerprint naming `fault` to a test build of the worker (hosts clear its
 * environment): `fp2:7e57fa17` + the fault's code + `n` (2 hex each) + 52 hex of `seed`.
 */
export const testFaultFp = (fault: keyof typeof FAULT_CODES, seed: string, n = 0): string =>
  `fp2:7e57fa17${FAULT_CODES[fault]}${n.toString(16).padStart(2, "0")}${blake3Hex(Buffer.from(seed)).slice(0, 52)}`;
/** The fixtures' made-up fingerprints of `a1` and `a2` (granted inside the project whatever the file holds). */
export const FP_A1 = fakeFp2("a1");
export const FP_A2 = fakeFp2("a2");
/** The location of `path` below the project folder (`/`-separated). */
export const projectLocation = (path: string): AssetLocation => ({ root: { kind: "project" }, path });
/** A linked folder of the fixtures (arch D40): a file outside the project is named below one. */
export const FIXTURE_FOLDER = "01jf0000000000000000000f1x";
/** The roots of the project at `dir` (`media/roots.ts`): its folder, and `folders` by id. */
export const testRoots = (dir: string, folders: Record<string, string> = {}): Roots => ({ project: dir, libraries: {}, folders });

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

export interface LookProject {
  readonly engine: Engine;
  readonly dir: string;
  /** The asset files: asset `a1` is the clip (present), `a2` is missing. */
  readonly media: string;
  readonly missing: string;
  /** `a1`'s fingerprint: `FP_A1` for a clip inside `dir` or no file, else the clip's own. */
  readonly fingerprint: string;
  /** Where its locations lead (fin-node's `Roots`): `dir`, and the linked folders of the files outside it. */
  readonly roots: Roots;
  /** The minted ids (`a1_<tag>`, spec 4 §4.9.1): `a1`, `a2` the assets, `c1`, `c2` their clips. */
  readonly ids: { readonly a1: string; readonly a2: string; readonly c1: string; readonly c2: string };
  /** The project's device tag, for spelling other ids it mints. */
  readonly tag: Tag;
}

/**
 * A project in `dir` over `serverData`: a1 (the AV1 file at `media`) on track t1 from 0 to
 * 0.4 s, and a2 (no file) from 2/5 to 4/5 s. Timeline `tl1` is 1080p by default.
 */
export async function lookProject(serverData: string, dir: string, media: string): Promise<LookProject> {
  const engine = await Engine.create(serverData, dir, "Look", "30");
  const missing = join(dir, "..", "gone.mp4");
  const video = { width: 160, height: 90, rate: "30" };
  // A clip inside the project is named below its folder (granted whatever its fingerprint); one
  // outside below a linked folder, granted only with its own fingerprint (6E Task 7b re-check).
  // `a2` is below a linked folder at the project's parent, with no file there.
  const rel = relative(dir, media);
  const inside = rel !== "" && !rel.startsWith("..") && !isAbsolute(rel);
  const stored = inside ? projectLocation(rel.split(sep).join("/")) : { root: { kind: "folder", id: FIXTURE_FOLDER }, path: basename(media) };
  const parent = "01jf0000000000000000000f2x";
  const roots = testRoots(dir, { [parent]: dirname(missing), ...(inside ? {} : { [FIXTURE_FOLDER]: dirname(media) }) });
  const fingerprint = !inside && existsSync(media) ? fastFingerprint(media) : FP_A1;
  const asset = (id: string, location: unknown) => ({ op: "asset.add", id, location, duration: "2/5", video, fingerprint: id === "$a1" ? fingerprint : fakeFp2(id.slice(1)) });
  const clip = (id: string, a: string, at: string) => ({ op: "clip.insert", id, track: "t1", at, asset: a, sourceIn: "0", duration: "2/5" });
  const committed = await engine.commit(tx("t1", 0, [asset("$a1", stored), asset("$a2", { root: { kind: "folder", id: parent }, path: basename(missing) }), clip("$c1", "$a1", "0"), clip("$c2", "$a2", "2/5")]));
  const b = (JSON.parse(committed) as { bindings: Record<string, string> }).bindings;
  const ids = { a1: b.$a1!, a2: b.$a2!, c1: b.$c1!, c2: b.$c2! };
  writeFileSync(join(dir, ".keep"), "");
  await engine.setRoots(JSON.stringify(roots));
  return { engine, dir, media, missing, fingerprint, roots, ids, tag: Tag.of(ids.a1) };
}
