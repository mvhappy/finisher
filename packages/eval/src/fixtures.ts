// Eval fixtures for the runner (plan 7H Task 2). A task names its fixtures as `{ref, as}`:
// `ref` an item id of `evals/fixtures.json`, `as` the file name it carries in the task's project.
// The runner never downloads: `resolveFixtures` maps each use to the cached file (the cache is
// `FIN_MEDIA_FIXTURES`, sp6 §13.3, filled by `node scripts/fixture-cache.mjs fetch|derive <id>`)
// and fails with the commands to run when any is missing. The manifest itself is checked by
// `scripts/check-eval-fixtures.mjs` in `pnpm gates`.
import { createHash } from "node:crypto";
import { createReadStream, existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { FixtureUse } from "./generated/eval-types.ts";

export const MANIFEST = "evals/fixtures.json";
/** Hex digits of the SHA-256 that name an item's cache folder (as `scripts/fixture-cache.mjs`). */
export const PREFIX = 16;

/** The fields of a manifest item the runner reads. */
export interface FixtureEntry {
  readonly id: string;
  readonly file: string;
  readonly sha256: string;
  readonly bytes: number;
  readonly derived?: unknown;
}

export type FixtureCode = "EVAL_FIXTURE_UNKNOWN" | "EVAL_FIXTURE_MISSING" | "EVAL_FIXTURE_HASH" | "EVAL_FIXTURE_CACHE_UNSET";

export class FixtureError extends Error {
  readonly code: FixtureCode;
  constructor(code: FixtureCode, message: string) {
    super(message);
    this.name = "FixtureError";
    this.code = code;
  }
}

export interface ResolvedFixture {
  readonly ref: string;
  readonly as: string;
  /** The cached file, at its pinned size. */
  readonly path: string;
}

/** The manifest's items under `root`. */
export function readManifest(root: string): FixtureEntry[] {
  const m = JSON.parse(readFileSync(join(root, MANIFEST), "utf8")) as { items?: unknown };
  if (!Array.isArray(m.items)) throw new Error(`${MANIFEST}: items must be a list`);
  return m.items as FixtureEntry[];
}

/** The fixture cache: `FIN_MEDIA_FIXTURES`, with no default. */
export function cacheDirFrom(env: Readonly<Record<string, string | undefined>>): string {
  const dir = env.FIN_MEDIA_FIXTURES;
  if (dir === undefined || dir === "") throw new FixtureError("EVAL_FIXTURE_CACHE_UNSET", "FIN_MEDIA_FIXTURES is not set: the fixture cache has no default");
  return dir;
}

/** Where `entry` sits in `cacheDir`. */
export function fixturePath(entry: Pick<FixtureEntry, "sha256" | "file">, cacheDir: string): string {
  return join(cacheDir, entry.sha256.slice(0, PREFIX), entry.file);
}

const command = (e: FixtureEntry): string => `node scripts/fixture-cache.mjs ${e.derived === undefined ? "fetch" : "derive"} ${e.id}`;

/** Each use's cached file. Unknown refs fail first; then every missing file is named at once. */
export function resolveFixtures(uses: readonly FixtureUse[], opts: { root: string; cacheDir: string }): ResolvedFixture[] {
  const entries = new Map(readManifest(opts.root).map((e) => [e.id, e]));
  const unknown = uses.filter((u) => !entries.has(u.ref)).map((u) => u.ref);
  if (unknown.length) throw new FixtureError("EVAL_FIXTURE_UNKNOWN", `not in ${MANIFEST}: ${unknown.join(", ")}`);
  const out: ResolvedFixture[] = [];
  const missing: string[] = [];
  for (const u of uses) {
    const e = entries.get(u.ref) as FixtureEntry;
    const path = fixturePath(e, opts.cacheDir);
    if (!existsSync(path) || statSync(path).size !== e.bytes) missing.push(command(e));
    out.push({ ref: u.ref, as: u.as, path });
  }
  if (missing.length) throw new FixtureError("EVAL_FIXTURE_MISSING", `fixtures missing from the cache ${opts.cacheDir}; run: ${missing.join("; ")}`);
  return out;
}

/** Resolves when the cached file's SHA-256 is the pinned one. */
export async function verifyFixture(entry: FixtureEntry, cacheDir: string): Promise<void> {
  const path = fixturePath(entry, cacheDir);
  const h = createHash("sha256");
  for await (const chunk of createReadStream(path)) h.update(chunk as Buffer);
  const got = h.digest("hex");
  if (got !== entry.sha256) throw new FixtureError("EVAL_FIXTURE_HASH", `${entry.id}: SHA-256 ${got} is not the pinned ${entry.sha256}; run ${command(entry)}`);
}
