// A task's fonts (plan 7H Task 12, `caption-too-long`; owner decision 2026-11-28). A caption is
// measured only with its pinned font's bytes, and the eval server never fetches a font
// (`FIN_FONTS_OFFLINE=1`, `server.ts`), so a task whose checks measure captions (`noOverflow`)
// names font catalog entries in `fonts`. Each entry's files are pinned by the built-in font
// catalog (`crates/fin-fonts/catalog/catalog.json`: SHA-256, size, upstream URLs at pinned commits,
// a licence on its own allow-list), fetched into the fixture cache at `<cache>/fonts/<sha256>` by
// `node scripts/fixture-cache.mjs font <entry>` (`pnpm eval fixtures font <entry>`), and copied
// here into the eval server's font cache `<server data>/fonts/<sha256>` before the server starts
// (`seedFonts`; the server's measurer may remember a missing file, so never after). The runner
// never downloads: a file missing from the fixture cache skips the task (`skipped: font <entry>`),
// as a missing fixture does; so does a cached file whose SHA-256 is not the pinned one (a broken
// font is never charged to the agent). Seeding happens once per server boot: a font fetched
// mid-run, or a resume that attaches to a live server, runs that key without its font.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, statSync } from "node:fs";
import { join } from "node:path";
import { catalogFiles, fontPath, readCatalog } from "../../../scripts/fixture-fonts.mjs";
import type { EvalTask } from "./generated/eval-types.ts";

/** A file a task's font needs is not in the fixture cache: the key is skipped, never failed. */
export class FontMissing extends Error {
  readonly entry: string;
  constructor(entry: string, message: string) {
    super(message);
    this.name = "FontMissing";
    this.entry = entry;
  }
}

/** One font file of a task, in the fixture cache at its pinned size. */
export interface TaskFont {
  readonly entry: string;
  readonly sha256: string;
  readonly size: number;
  readonly path: string;
}

type Env = Readonly<Record<string, string | undefined>>;

/** Whether the file at `path` is `size` bytes with SHA-256 `sha256` (a font is at most a few MB). */
const pinned = (path: string, sha256: string, size: number): boolean => existsSync(path) && statSync(path).size === size && createHash("sha256").update(readFileSync(path)).digest("hex") === sha256;

/** Each file of `task`'s fonts in the cache (`FIN_MEDIA_FIXTURES`), or `FontMissing` for the first entry with one missing. */
export function taskFonts(task: Pick<EvalTask, "id" | "fonts">, env: Env, catalog: unknown = readCatalog()): TaskFont[] {
  const out: TaskFont[] = [];
  for (const entry of task.fonts ?? []) {
    let files;
    try {
      files = catalogFiles(catalog, entry);
    } catch (e) {
      throw new Error(`${task.id}: ${(e as Error).message}`);
    }
    const cache = env.FIN_MEDIA_FIXTURES;
    for (const f of files) {
      const path = cache ? fontPath(cache, f.sha256) : "";
      if (!cache || !existsSync(path) || statSync(path).size !== f.size) {
        throw new FontMissing(entry, `font ${entry} is not in the fixture cache${cache ? ` ${cache}` : " (FIN_MEDIA_FIXTURES is not set)"}; run: node scripts/fixture-cache.mjs font ${entry}`);
      }
      if (!pinned(path, f.sha256, f.size)) throw new FontMissing(entry, `font ${entry}: ${path} is not its pinned SHA-256 ${f.sha256}; run: node scripts/fixture-cache.mjs font ${entry}`);
      out.push({ entry, sha256: f.sha256, size: f.size, path });
    }
  }
  return out;
}

/** The cached font files of every task of a run, once each; a task whose fonts are missing is left out (its keys skip). */
export function runFonts(tasks: ReadonlyArray<Pick<EvalTask, "id" | "fonts">>, env: Env, catalog: unknown = readCatalog()): TaskFont[] {
  const out = new Map<string, TaskFont>();
  for (const t of tasks) {
    try {
      for (const f of taskFonts(t, env, catalog)) if (!out.has(f.sha256)) out.set(f.sha256, f);
    } catch (e) {
      if (!(e instanceof FontMissing)) throw e;
    }
  }
  return [...out.values()];
}

/**
 * Copies each file into `<dataDir>/fonts/<sha256>` (through a temp, so the server never sees half
 * a file) unless it is there with its pinned size and SHA-256 (a copy with other bytes is
 * replaced); the server verifies the SHA-256 on every use too. A copy,
 * never a link, so the server's cache never reaches into the fixture cache. The hashes copied.
 */
export function seedFonts(dataDir: string, fonts: readonly TaskFont[]): string[] {
  if (fonts.length === 0) return [];
  const dir = join(dataDir, "fonts");
  mkdirSync(dir, { recursive: true });
  const copied: string[] = [];
  for (const f of fonts) {
    const to = join(dir, f.sha256);
    if (pinned(to, f.sha256, f.size)) continue;
    copyFileSync(f.path, `${to}.part`);
    renameSync(`${to}.part`, to);
    copied.push(f.sha256);
  }
  return copied;
}
