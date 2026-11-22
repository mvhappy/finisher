// Fixtures for the media kinds (6A plan Task 12): an AV1 clip written by `fin-codecs`'
// `make_fixture` example (no media file is committed), and a project over it.
import { execFileSync } from "node:child_process";
import { closeSync, copyFileSync, existsSync, mkdirSync, openSync, readSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { blake3Hex, Engine } from "@finisher/fin-node";
import { Tag } from "./tagged-ids.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..");

/** Writes a 160×90 AV1 pattern clip of `frames` frames at 30 fps to `out` (built on first use). */
export function makeAv1Fixture(out: string, frames = 12): void {
  mkdirSync(dirname(out), { recursive: true });
  execFileSync("cargo", ["run", "-q", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", out, "--frames", String(frames), "--size", "160x90", "--rate", "30"], {
    cwd: ROOT,
    stdio: ["ignore", "ignore", "inherit"],
    timeout: 600_000,
  });
}

/**
 * `fin_probe`'s fast fingerprint of the file at `path` (`fp1:` + BLAKE3 of its size and mtime,
 * then the whole file under 192 KiB, else 64 KiB at its start, middle and end). A manifest grants
 * an absolute original only when this matches the model's (6E Task 7b re-check).
 */
export function fastFingerprint(path: string): string {
  const st = statSync(path, { bigint: true });
  const size = Number(st.size);
  const head = Buffer.alloc(16);
  head.writeBigUInt64LE(st.size, 0);
  head.writeBigInt64LE(st.mtimeNs, 8);
  const sample = 64 * 1024;
  const spans: [number, number][] = size < 3 * sample ? [[0, size]] : [0, Math.floor(size / 2) - sample / 2, size - sample].map((o) => [o, sample]);
  const fd = openSync(path, "r");
  try {
    const parts = spans.map(([at, n]) => {
      const b = Buffer.alloc(n);
      readSync(fd, b, 0, n, at);
      return b;
    });
    return `fp1:${blake3Hex(Buffer.concat([head, ...parts]))}`;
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

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: 2, ops });

export interface LookProject {
  readonly engine: Engine;
  readonly dir: string;
  /** The asset files: asset `a1` is the clip (present), `a2` is missing. */
  readonly media: string;
  readonly missing: string;
  /** `a1`'s fingerprint: `fp-a1` for a clip inside `dir` (stored relative) or no file, else the clip's own. */
  readonly fingerprint: string;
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
  // A clip inside the project is stored relative (granted whatever its fingerprint); one outside
  // is absolute, granted only with its own fingerprint (6E Task 7b re-check).
  const rel = relative(dir, media);
  const inside = rel !== "" && !rel.startsWith("..") && !isAbsolute(rel);
  const stored = inside ? rel.split(sep).join("/") : media;
  const fingerprint = !inside && existsSync(media) ? fastFingerprint(media) : "fp-a1";
  const asset = (id: string, path: string) => ({ op: "asset.add", id, path, duration: "2/5", video, fingerprint: id === "$a1" ? fingerprint : `fp-${id.slice(1)}` });
  const clip = (id: string, a: string, at: string) => ({ op: "clip.insert", id, track: "t1", at, asset: a, sourceIn: "0", duration: "2/5" });
  const committed = await engine.commit(tx("t1", 0, [asset("$a1", stored), asset("$a2", missing), clip("$c1", "$a1", "0"), clip("$c2", "$a2", "2/5")]));
  const b = (JSON.parse(committed) as { bindings: Record<string, string> }).bindings;
  const ids = { a1: b.$a1!, a2: b.$a2!, c1: b.$c1!, c2: b.$c2! };
  writeFileSync(join(dir, ".keep"), "");
  return { engine, dir, media, missing, fingerprint, ids, tag: Tag.of(ids.a1) };
}
