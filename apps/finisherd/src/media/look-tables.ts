// The sources a `media.look` or `media.previewFrames` job reads (#224's memory preflight, after
// `prepare`): its `in/manifest.json` lists the assets its plans reference, with the `1080` proxy
// `attachProxies` found for each, and its `in/snapshot.json` their probe facts. A worker reads a
// listed proxy through a frame reader whose table it copies (`thumbs_source.rs`), an original
// through a frame reader, at most `LOOK_FRAMES_OPEN` at once (`open_cache.rs`); a proxy has a
// sample a frame of its source, so the source's counts stand for it.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { type SourceTables, sourceTables } from "./table-memory.ts";

const obj = (v: unknown): Record<string, unknown> | undefined => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined);

/**
 * The sources the job prepared in `inDir` reads (`{tables}` for its `extra`): none when its files
 * say none, or cannot be read (best effort: counts it cannot read never fail the job).
 */
export async function lookTables(inDir: string): Promise<{ readonly tables?: SourceTables[] }> {
  const read = async (f: string): Promise<unknown> => JSON.parse(await readFile(join(inDir, f), "utf8")) as unknown;
  const files = await Promise.all([read("manifest.json"), read("snapshot.json")]).catch(() => undefined);
  if (files === undefined) return {};
  const [manifest, snapshot] = files;
  const listed = obj(manifest)?.assets;
  const assets = obj(obj(obj(snapshot)?.project)?.assets) ?? {};
  if (!Array.isArray(listed)) return {};
  const tables = listed.flatMap((entry) => {
    const m = obj(entry);
    const id = typeof m?.asset === "string" ? m.asset : undefined;
    if (id === undefined || m?.kind !== "media") return [];
    const t = sourceTables(Object.hasOwn(assets, id) ? assets[id] : undefined, id);
    const proxied = Array.isArray(m.proxies) && m.proxies.length > 0;
    return t === undefined ? [] : [{ ...t, frames: 1, copies: proxied ? 1 : 0 }];
  });
  return tables.length === 0 ? {} : { tables };
}
