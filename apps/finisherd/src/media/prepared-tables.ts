// The sources a job reads, counted from what its `prepare` wrote in its `in/` (#224's memory
// preflight after `prepare`): `in/snapshot.json` (the branch: timelines, assets and their probe
// facts) and `in/manifest.json` (the assets its plans reference, with the `1080` proxy
// `attachProxies` found for each and the `pcm48` entries `attachPcm` found). Best effort: files
// it cannot read count no source, and never fail the job.
//
// - **A look or a preview frame** reads a listed proxy through a frame reader whose table it
//   copies (`thumbs_source.rs`), an original through a frame reader, at most `LOOK_FRAMES_OPEN`
//   at once (`open_cache.rs`); a proxy has a sample a frame of its source, so the source's counts
//   stand for it.
// - **A listen** reads an asset with a `pcm48` entry from it (`CachedSource`: no decoder, no
//   table) and decodes the rest through its mixes' pools (`media/audio-readers.ts`).
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { listenReaders, type MixTimeline, mixItems } from "./audio-readers.ts";
import { rational } from "./look.ts";
import { type SourceTables, sourceTables } from "./table-memory.ts";

const obj = (v: unknown): Record<string, unknown> | undefined => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined);

/** `in/manifest.json` and `in/snapshot.json` of `inDir`, `undefined` when either cannot be read. */
async function prepared(inDir: string): Promise<{ manifest: Record<string, unknown>; project: Record<string, unknown> } | undefined> {
  const read = async (f: string): Promise<unknown> => JSON.parse(await readFile(join(inDir, f), "utf8")) as unknown;
  const files = await Promise.all([read("manifest.json"), read("snapshot.json")]).catch(() => undefined);
  const manifest = obj(files?.[0]);
  const project = obj(obj(files?.[1])?.project);
  return manifest === undefined || project === undefined ? undefined : { manifest, project };
}

const assetsOf = (project: Record<string, unknown>): Record<string, unknown> => obj(project.assets) ?? {};
const factsOf = (assets: Record<string, unknown>, id: string): unknown => (Object.hasOwn(assets, id) ? assets[id] : undefined);
const tablesExtra = (tables: SourceTables[]): { readonly tables?: SourceTables[] } => (tables.length === 0 ? {} : { tables });

/** The sources a look or a preview frame prepared in `inDir` reads (`{tables}` for its `extra`). */
export async function lookTables(inDir: string): Promise<{ readonly tables?: SourceTables[] }> {
  const files = await prepared(inDir);
  const listed = files?.manifest.assets;
  if (files === undefined || !Array.isArray(listed)) return {};
  const assets = assetsOf(files.project);
  return tablesExtra(
    listed.flatMap((entry) => {
      const m = obj(entry);
      const id = typeof m?.asset === "string" ? m.asset : undefined;
      if (id === undefined || m?.kind !== "media") return [];
      const t = sourceTables(factsOf(assets, id), id);
      const proxied = Array.isArray(m.proxies) && m.proxies.length > 0;
      return t === undefined ? [] : [{ ...t, frames: 1, copies: proxied ? 1 : 0 }];
    }),
  );
}

/**
 * The sources a listen of `timeline` from `from` to `to` prepared in `inDir` decodes, each with
 * its audio readers (`{tables}` for its `extra`): an asset with a `pcm48` entry is read from it
 * and not counted.
 */
export async function listenTables(inDir: string, timeline: string, from: string, to: string): Promise<{ readonly tables?: SourceTables[] }> {
  const files = await prepared(inDir);
  const [lo, hi] = [rational(from), rational(to)];
  const timelines = files?.project.timelines;
  if (files === undefined || lo === undefined || hi === undefined || !Array.isArray(timelines)) return {};
  const tls = timelines as ReadonlyArray<MixTimeline>;
  const tl = tls.find((t) => obj(t)?.id === timeline);
  if (tl === undefined) return {};
  const cached = new Set(Object.keys(obj(files.manifest.pcm) ?? {}));
  const secs = (r: { n: bigint; d: bigint }): number => Number(r.n) / Number(r.d);
  const items = mixItems(tls, tl, secs(lo), secs(hi)).filter((i) => !cached.has(i.asset));
  const assets = assetsOf(files.project);
  return tablesExtra(
    [...listenReaders(items, secs(lo))].flatMap(([id, readers]) => {
      const t = sourceTables(factsOf(assets, id), id);
      return t === undefined ? [] : [{ ...t, readers }];
    }),
  );
}
