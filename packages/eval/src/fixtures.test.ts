import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { afterAll, describe, expect, it } from "vitest";
import { FixtureError, cacheDirFrom, fixturePath, readManifest, resolveFixtures, verifyFixture } from "./fixtures.ts";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));
const dirs: string[] = [];
const tmp = (): string => {
  const d = mkdtempSync(join(tmpdir(), "fin-eval-fixtures-"));
  dirs.push(d);
  return d;
};
afterAll(() => {
  for (const d of dirs) rmSync(d, { recursive: true, force: true });
});

const sha = (b: Buffer): string => createHash("sha256").update(b).digest("hex");
const CLIP = Buffer.from("not really a film");
const WORDS = Buffer.from("[]\n");

function setup(): { root: string; cache: string } {
  const root = tmp();
  const cache = tmp();
  const meta = { source: "test", release: "r1", licence: "CC-BY-4.0", licenceUrl: "https://example.org/l", licenceReadAt: "2026-11-18", attribution: "Example" };
  const items = [
    { id: "clip", url: "https://example.org/clip.mp4", file: "clip.mp4", sha256: sha(CLIP), bytes: CLIP.length, ...meta },
    { id: "words", file: "words.json", sha256: sha(WORDS), bytes: WORDS.length, derived: { from: "clip", recipe: { kind: "concat" } }, ...meta },
  ];
  mkdirSync(join(root, "evals"));
  writeFileSync(join(root, "evals", "fixtures.json"), JSON.stringify({ v: 1, items }));
  return { root, cache };
}

function put(cache: string, sha256: string, file: string, body: Buffer): string {
  const p = join(cache, sha256.slice(0, 16), file);
  mkdirSync(join(cache, sha256.slice(0, 16)), { recursive: true });
  writeFileSync(p, body);
  return p;
}

const codeOf = (f: () => unknown): string => {
  try {
    f();
  } catch (e) {
    return e instanceof FixtureError ? `${e.code}: ${e.message}` : `not a FixtureError: ${String(e)}`;
  }
  return "no error";
};

describe("eval fixtures", () => {
  it("resolves a task's {ref, as} to the cached file", () => {
    const { root, cache } = setup();
    const p = put(cache, sha(CLIP), "clip.mp4", CLIP);
    expect(resolveFixtures([{ ref: "clip", as: "film.mp4" }], { root, cacheDir: cache })).toEqual([{ ref: "clip", as: "film.mp4", path: p }]);
  });

  it("names the cache script's command for every missing fixture, and refuses unknown refs", () => {
    const { root, cache } = setup();
    const missing = codeOf(() => resolveFixtures([{ ref: "clip", as: "a.mp4" }, { ref: "words", as: "w.json" }], { root, cacheDir: cache }));
    expect(missing).toMatch(/^EVAL_FIXTURE_MISSING: /);
    expect(missing).toContain("node scripts/fixture-cache.mjs fetch clip");
    expect(missing).toContain("node scripts/fixture-cache.mjs derive words");
    // A file of another size is not the pinned one.
    put(cache, sha(CLIP), "clip.mp4", Buffer.from("short"));
    expect(codeOf(() => resolveFixtures([{ ref: "clip", as: "a.mp4" }], { root, cacheDir: cache }))).toMatch(/^EVAL_FIXTURE_MISSING: .*fetch clip/);
    expect(codeOf(() => resolveFixtures([{ ref: "nope", as: "a.mp4" }], { root, cacheDir: cache }))).toMatch(/^EVAL_FIXTURE_UNKNOWN: .*nope/);
  });

  it("verifyFixture checks the full SHA-256", async () => {
    const { root, cache } = setup();
    const entry = readManifest(root).find((e) => e.id === "clip");
    if (!entry) throw new Error("no clip");
    put(cache, sha(CLIP), "clip.mp4", Buffer.from("NOT really a film"));
    await expect(verifyFixture(entry, cache)).rejects.toMatchObject({ code: "EVAL_FIXTURE_HASH" });
    put(cache, sha(CLIP), "clip.mp4", CLIP);
    await expect(verifyFixture(entry, cache)).resolves.toBeUndefined();
  });

  it("readManifest refuses an invalid manifest and a file that escapes its folder", () => {
    const withFile = (file: unknown): string => {
      const { root } = setup();
      const m = JSON.parse(readFileSync(join(root, "evals", "fixtures.json"), "utf8")) as { items: Array<Record<string, unknown>> };
      m.items[0]!.file = file;
      writeFileSync(join(root, "evals", "fixtures.json"), JSON.stringify(m));
      return root;
    };
    for (const file of ["../../escape.mp4", "/etc/passwd", "a/b.mp4", "a\\b.mp4", "..", "a..b.mp4", "C:\\x.mp4", 7]) {
      expect(() => readManifest(withFile(file)), String(file)).toThrow(/clip|file/);
    }
    // The gate's own checks: a bad hash, an unknown key, an NC licence.
    for (const [k, v] of [["sha256", "xyz"], ["extra", 1], ["licence", "CC-BY-NC-4.0"]] as const) {
      const { root } = setup();
      const m = JSON.parse(readFileSync(join(root, "evals", "fixtures.json"), "utf8")) as { items: Array<Record<string, unknown>> };
      m.items[0]![k] = v;
      writeFileSync(join(root, "evals", "fixtures.json"), JSON.stringify(m));
      expect(() => readManifest(root), k).toThrow(/not valid/);
    }
    expect(readManifest(setup().root).map((e) => e.id)).toEqual(["clip", "words"]);
  });

  it("the cache comes from FIN_MEDIA_FIXTURES, with no default", () => {
    expect(cacheDirFrom({ FIN_MEDIA_FIXTURES: "/x/cache" })).toBe("/x/cache");
    expect(codeOf(() => cacheDirFrom({}))).toMatch(/^EVAL_FIXTURE_CACHE_UNSET: /);
  });

  it("puts files where scripts/fixture-cache.mjs does, and reads the repository's manifest", async () => {
    const cacheScript = (await import(pathToFileURL(join(REPO, "scripts", "fixture-cache.mjs")).href)) as { cachePath(dir: string, it: { sha256: string; file: string }): string };
    const it = { id: "x", file: "a.mp4", sha256: "ab".repeat(32), bytes: 1 };
    expect(fixturePath(it, "/c")).toBe(cacheScript.cachePath("/c", it));
    expect(Array.isArray(readManifest(REPO))).toBe(true);
  });
});
