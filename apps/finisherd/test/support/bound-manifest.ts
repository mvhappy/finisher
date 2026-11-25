// A job's `in/manifest.json` and its binding (`in/inputs.local.json`, #327) from a manifest in the
// shape tests describe it: each asset's `original` (its file here, or `null` with `refused`) and
// the font cache and font files by path. The host's own readers (a look's SVG and template
// checks) take the places from the binding, as the materialiser wrote them.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

interface Recorded {
  readonly path: string;
  readonly size?: number;
  readonly mtimeNs?: string;
  readonly fileId?: string;
}

export interface DescribedManifest {
  readonly assets: ReadonlyArray<{ readonly asset: string; readonly original?: Recorded | null; readonly refused?: string; readonly [k: string]: unknown }>;
  readonly fonts?: { readonly cache?: string; readonly files?: ReadonlyArray<{ readonly sha256: string; readonly original: Recorded }> };
}

export function writeBoundManifest(inDir: string, m: DescribedManifest): void {
  const bound: Record<string, unknown> = {};
  const assets = m.assets.map(({ original, refused, ...a }) => {
    const input = `asset:${a.asset}`;
    bound[input] = original == null ? { type: "absent", ...(refused === undefined ? {} : { reason: refused }) } : { type: "present", ...original };
    return { proxies: [], ...a, input };
  });
  const files = (m.fonts?.files ?? []).map((f, i) => {
    const input = `font:f${i}`;
    bound[input] = { type: "present", ...f.original };
    return { sha256: f.sha256, input };
  });
  if (m.fonts?.cache !== undefined) bound.fonts = { type: "presentDir", dir: m.fonts.cache };
  const fonts = { ...(m.fonts?.cache === undefined ? {} : { cacheInput: "fonts" }), files };
  writeFileSync(join(inDir, "manifest.json"), JSON.stringify({ version: 2, assets, fonts }));
  writeFileSync(join(inDir, "inputs.local.json"), JSON.stringify({ version: 1, inputs: bound }));
}
