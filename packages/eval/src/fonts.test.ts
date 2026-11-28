// A task's fonts (plan 7H Task 12): resolved from the built-in font catalog to files in the
// fixture cache, and copied into the eval server's font cache before it starts.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { FontMissing, runFonts, seedFonts, taskFonts } from "./fonts.ts";

const dirs: string[] = [];
const tmp = (): string => {
  const d = mkdtempSync(join(tmpdir(), "fin-eval-fonts-"));
  dirs.push(d);
  return d;
};
afterAll(() => {
  for (const d of dirs) rmSync(d, { recursive: true, force: true });
});

const sha = (b: Buffer): string => createHash("sha256").update(b).digest("hex");
const REGULAR = Buffer.from("regular font bytes");
const BOLD = Buffer.from("bold font bytes!");
const style = (id: string, body: Buffer) => ({ id, weight: 400, italic: false, file: { sha256: sha(body), size: body.length, format: "ttf", faces: [] }, sources: [{ url: "https://example.org/f.ttf" }] });
const CATALOG = {
  catalogVersion: "2026.11.1",
  fallback: [],
  entries: [
    { id: "sans", family: "Sans", licence: { spdx: "OFL-1.1", url: "https://example.org/ofl" }, homepage: "https://example.org", scripts: ["Latn"], styles: [style("regular", REGULAR), style("bold", BOLD), style("medium", REGULAR)] },
  ],
};

/** A fixture cache holding `bodies` under `fonts/<sha256>`. */
function cacheWith(...bodies: Buffer[]): string {
  const cache = tmp();
  mkdirSync(join(cache, "fonts"));
  for (const b of bodies) writeFileSync(join(cache, "fonts", sha(b)), b);
  return cache;
}

describe("task fonts", () => {
  it("resolves an entry to its distinct cached files; a task without fonts has none", () => {
    const cache = cacheWith(REGULAR, BOLD);
    const env = { FIN_MEDIA_FIXTURES: cache };
    expect(taskFonts({ id: "t", fonts: [] }, env, CATALOG)).toEqual([]);
    expect(taskFonts({ id: "t" }, {}, CATALOG)).toEqual([]);
    const got = taskFonts({ id: "t", fonts: ["sans"] }, env, CATALOG);
    expect(got.map((f) => [f.entry, f.sha256, f.path])).toEqual([
      ["sans", sha(REGULAR), join(cache, "fonts", sha(REGULAR))],
      ["sans", sha(BOLD), join(cache, "fonts", sha(BOLD))],
    ]);
  });

  it("a file missing from the cache (or no cache, or a file of another size) is FontMissing naming the command; an unknown entry is a task error", () => {
    const short = cacheWith(REGULAR);
    writeFileSync(join(short, "fonts", sha(BOLD)), "bold"); // another size
    for (const env of [{ FIN_MEDIA_FIXTURES: cacheWith(REGULAR) }, { FIN_MEDIA_FIXTURES: short }, {}]) {
      const err = (() => {
        try {
          taskFonts({ id: "t", fonts: ["sans"] }, env, CATALOG);
        } catch (e) {
          return e;
        }
        return undefined;
      })();
      expect(err).toBeInstanceOf(FontMissing);
      expect((err as FontMissing).entry).toBe("sans");
      expect((err as Error).message).toMatch(/fixture-cache\.mjs font sans/);
    }
    expect(() => taskFonts({ id: "t", fonts: ["serif"] }, {}, CATALOG)).toThrow(/t: no font catalog entry serif/);
  });

  it("a cached file of the pinned size but other bytes is FontMissing: the task skips, never runs the agent without its font", () => {
    const cache = cacheWith(REGULAR);
    writeFileSync(join(cache, "fonts", sha(BOLD)), Buffer.alloc(BOLD.length, 0x41)); // same size, wrong hash
    expect(() => taskFonts({ id: "t", fonts: ["sans"] }, { FIN_MEDIA_FIXTURES: cache }, CATALOG)).toThrow(FontMissing);
    expect(() => taskFonts({ id: "t", fonts: ["sans"] }, { FIN_MEDIA_FIXTURES: cache }, CATALOG)).toThrow(/not its pinned SHA-256/);
  });

  it("runFonts: the run's cached files once each, a task whose fonts are missing left out", () => {
    const cache = cacheWith(REGULAR, BOLD);
    const env = { FIN_MEDIA_FIXTURES: cache };
    const got = runFonts([{ id: "a", fonts: ["sans"] }, { id: "b", fonts: ["sans"] }, { id: "c" }], env, CATALOG);
    expect(got.map((f) => f.sha256)).toEqual([sha(REGULAR), sha(BOLD)]);
    expect(runFonts([{ id: "a", fonts: ["sans"] }], { FIN_MEDIA_FIXTURES: cacheWith(REGULAR) }, CATALOG)).toEqual([]);
  });

  it("seedFonts copies each file into <server data>/fonts/<sha256>, keeps one already there, replaces one of another size", () => {
    const cache = cacheWith(REGULAR, BOLD);
    const fonts = taskFonts({ id: "t", fonts: ["sans"] }, { FIN_MEDIA_FIXTURES: cache }, CATALOG);
    const data = tmp();
    expect(seedFonts(data, fonts)).toEqual([sha(REGULAR), sha(BOLD)]);
    expect(readFileSync(join(data, "fonts", sha(REGULAR)))).toEqual(REGULAR);
    expect(readFileSync(join(data, "fonts", sha(BOLD)))).toEqual(BOLD);
    // A copy, not a link: the server's cache never reaches into the fixture cache.
    expect(statSync(join(data, "fonts", sha(BOLD))).ino).not.toBe(statSync(join(cache, "fonts", sha(BOLD))).ino);
    writeFileSync(join(data, "fonts", sha(BOLD)), "torn");
    expect(seedFonts(data, fonts)).toEqual([sha(BOLD)]);
    expect(readFileSync(join(data, "fonts", sha(BOLD)))).toEqual(BOLD);
    // A copy of the pinned size but other bytes is hashed and replaced.
    writeFileSync(join(data, "fonts", sha(REGULAR)), Buffer.alloc(REGULAR.length, 0x41));
    expect(seedFonts(data, fonts)).toEqual([sha(REGULAR)]);
    expect(readFileSync(join(data, "fonts", sha(REGULAR)))).toEqual(REGULAR);
    expect(seedFonts(data, [])).toEqual([]);
    expect(existsSync(join(data, "fonts", `${sha(BOLD)}.part`))).toBe(false);
  });
});
