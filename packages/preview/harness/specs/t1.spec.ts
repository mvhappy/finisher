// 6F Task 21 (spec §13.2–13.4, Decision 25): the compositor in the browser against the CPU
// reference computed in the same page, from the same plan and the same pictures (no golden image
// is committed). The cases are `fin-compositor`'s corpus as `corpus_json` exports it (`corpus.ts`):
// every 6A case (`tests/corpus/*.json`), the picture cases, every eval corpus project at each of
// its frames through the 6D corpus provider (masks, mask lists, mattes, LUTs, groups, adjustment
// layers, frame blending) and the transition ends. Video frames reach the GPU as planes, through
// the YUV ingest native uses.
//
// - `t1_corpus_in_browser`: each 6A, picture and layer case's GPU output within T1 of the in-page
//   reference (`compare.rs`: over2 ≤ 0.001, max |Δ| ≤ 8, PSNR ≥ 50 dB), skipping what the reference
//   skips and nothing else;
// - `t0_reference_in_browser_equals_committed`: the in-page reference's BLAKE3 equals the committed
//   T0 hash of every golden case the export holds (`golden/t0.json`, `pictures.json`, and the eval
//   corpus frames of `group.json`, `mask.json`, `adjust.json`, `frame_blend.json`) and, for every
//   case, the native reference's; every golden key is met but the named native-only ones;
// - `transitions_bit_exact_ends`: at progress 0 and 1 a transition's frame equals its single side
//   (`A′`, `B′`) byte for byte, on the GPU and in the reference.
//
// Each row's numbers are annotated and written to `t1.json` in the results folder.
import { writeFileSync } from "node:fs";
import type {} from "../harness.ts";
import type { ParityReport, ParityRow } from "../parity-rows.ts";
import { committedT0, corpus, NATIVE_ONLY, parity, serveParity } from "../corpus.ts";
import { expect, test } from "../fixtures.ts";

const reports = new Map<string, ParityReport>();
/** The page's rows, once per shell. */
async function report(page: import("@playwright/test").Page, shell: string): Promise<ParityReport> {
  const had = reports.get(shell);
  if (had !== undefined) return had;
  await serveParity(page);
  const r = await page.evaluate(() => window.__harness.parity.rows());
  reports.set(shell, r);
  return r;
}

const show = (r: ParityRow): string => (r.t1 === undefined ? `GPU failed: ${r.gpuError}` : `${r.t1.psnr === null ? "inf" : r.t1.psnr.toFixed(2)} dB, max ${r.t1.maxAbs}, over2 ${r.t1.over2.toFixed(5)}`);

/** min / max of each T1 measure over `rows`. */
function range(rows: readonly ParityRow[]): Record<string, unknown> {
  const t = rows.flatMap((r) => (r.t1 === undefined ? [] : [r.t1]));
  const finite = t.flatMap((m) => (m.psnr === null ? [] : [m.psnr]));
  return { cases: rows.length, equal: t.filter((m) => m.psnr === null).length, minPsnr: finite.length ? Math.min(...finite) : null, maxAbs: Math.max(0, ...t.map((m) => m.maxAbs)), maxOver2: Math.max(0, ...t.map((m) => m.over2)) };
}

test.describe("t1", () => {
  test.beforeAll(() => {
    test.setTimeout(1_800_000);
    corpus();
    parity();
  });

  test("t1_corpus_in_browser", async ({ opened, shell }, info) => {
    test.setTimeout(1_200_000);
    const all = (await report(opened.page, shell)).rows;
    const cases = corpus().cases;
    const rows = all.filter((r) => r.group !== "ends");
    // Not vacuous: every 6A, picture and layer case of the export was drawn.
    expect(rows.length).toBe(cases.filter((c) => c.group !== "ends").length);
    expect(rows.filter((r) => r.group === "6a").length).toBeGreaterThanOrEqual(33);
    expect(rows.filter((r) => r.group === "layers").length).toBeGreaterThanOrEqual(150);
    const byGroup = Object.fromEntries(["6a", "pictures", "layers"].map((g) => [g, range(rows.filter((r) => r.group === g))]));
    info.annotations.push({ type: "t1", description: JSON.stringify({ shell, adapter: (await report(opened.page, shell)).adapter, byGroup }) });
    writeFileSync(info.outputPath("t1.json"), JSON.stringify({ shell, byGroup, rows }, null, 1));
    const failed: string[] = [];
    for (const r of rows) {
      info.annotations.push({ type: r.group, description: `${r.name}: ${show(r)}` });
      expect(r.missed, `${r.name}: keys the recording does not hold`).toEqual([]);
      if (r.t1 === undefined || !r.t1.passes) failed.push(`${r.name}: ${show(r)}`);
      // The GPU leaves out what the reference leaves out, and nothing else.
      if (r.gpuSkipped !== undefined) expect(r.gpuSkipped, `${r.name}: GPU skips`).toEqual(r.referenceSkipped);
    }
    expect(failed, `outside T1 (${shell})`).toEqual([]);
  });

  test("t0_reference_in_browser_equals_committed", async ({ opened, shell }, info) => {
    const rows = (await report(opened.page, shell)).rows;
    const cases = new Map(corpus().cases.map((c) => [`${c.group}/${c.name}`, c]));
    const golden = committedT0();
    let committed = 0;
    const met = new Set<string>();
    for (const r of rows) {
      const c = cases.get(`${r.group}/${r.name}`)!;
      // Every case: the wasm reference in the page is the native reference, bit for bit.
      expect(r.reference, `${r.group}/${r.name}: in-page reference vs native`).toBe(c.native);
      expect(r.referenceSkipped, `${r.name}: skips`).toEqual(c.skipped);
      if (r.group === "ends") continue;
      const g = golden.get(r.name);
      // The 6A and picture cases all have a committed hash; a layer frame has one when a 6D golden holds it.
      if (r.group !== "layers") expect(g, `${r.name} has a committed T0 hash`).toBeDefined();
      if (g === undefined) continue;
      expect(r.reference, `${r.name}: in-page reference vs ${g.golden}`).toBe(g.hash);
      met.add(r.name);
      committed++;
    }
    // Every committed key was met in the page, but the named native-only ones (which must be keys).
    const nativeOnly = new Set(Object.values(NATIVE_ONLY).flat());
    for (const [file, names] of Object.entries(NATIVE_ONLY)) for (const n of names) expect(golden.get(n)?.golden, `${n} is a key of ${file}`).toBe(file);
    const unmet = [...golden.keys()].filter((k) => !met.has(k) && !nativeOnly.has(k));
    info.annotations.push({ type: "t0", description: `${committed} cases equal the committed T0 hashes (${nativeOnly.size} native-only); ${rows.length} equal the native reference` });
    expect(unmet, "golden cases the browser never met").toEqual([]);
    expect([...met].filter((k) => nativeOnly.has(k)), "a native-only case is exported: drop it from NATIVE_ONLY").toEqual([]);
  });

  test("transitions_bit_exact_ends", async ({ opened, shell }, info) => {
    const rows = (await report(opened.page, shell)).rows.filter((r) => r.group === "ends");
    expect(rows.length).toBe(corpus().cases.filter((c) => c.group === "ends").length);
    expect(rows.length).toBeGreaterThan(0);
    for (const r of rows) expect(r.missed, `${r.name}: keys the recording does not hold`).toEqual([]);
    // The end on the GPU is within T1 of the reference, as every other case.
    const outside = rows.filter((r) => r.t1 === undefined || !r.t1.passes).map((r) => `${r.name}: ${show(r)}`);
    expect(outside, `ends outside T1 (${shell})`).toEqual([]);
    const off = rows.filter((r) => r.ends === undefined || !r.ends.gpu || !r.ends.reference).map((r) => `${r.name}: ${r.gpuError ?? JSON.stringify(r.ends)}`);
    info.annotations.push({ type: "ends", description: `${rows.length - off.length} of ${rows.length} ends equal their side on the GPU and in the reference (${shell})` });
    expect(off).toEqual([]);
  });
});
