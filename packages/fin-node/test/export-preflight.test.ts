// The export preflight over the real binding (6E plan Task 8a): `renderFacts` fed into
// `exportPreflight`, and the format templates a pack ships (the native tests in
// `crates/fin-media/tests/export_preflight.rs` cover the refusals one by one).
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type PreflightFacts, type RenderFacts, SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { Engine, exportPreflight, type FinNodeError } from "../index.js";
import { packTemplate } from "./pack-templates.ts";

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-node-preflight-")));
  process.env.FIN_FONTS_OFFLINE = "1";
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  delete process.env.FIN_FONTS_OFFLINE;
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
const video = { width: 160, height: 90, rate: "30" };
const clip = (id: string, asset: string, at: string) => ({ op: "clip.insert", id, track: "t1", at, asset, sourceIn: "0", duration: "5" });

function thrown(f: () => unknown): FinNodeError {
  try {
    f();
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a throw");
}

test("the binding serves no template: the kernel compiles in none, a template is a pack's", async () => {
  const finNode = (await import("../index.js")) as Record<string, unknown>;
  expect(finNode.templateList).toBeUndefined();
  expect(finNode.templateFind).toBeUndefined();
});

test("renderFacts into exportPreflight: every missing original listed, a proxy never stands in", async () => {
  const sd = join(tmp, "sd");
  const dir = join(tmp, "p");
  const roots = JSON.stringify({ project: dir, libraries: {}, folders: {} });
  const e = (engine = await Engine.create(sd, dir, "Preflight", "30"));
  const committed = await e.commit(
    tx("t1", 0, [
      // Below the project folder, with made-up `fp2` fingerprints: neither file is there (arch D40).
      { op: "asset.add", id: "$a1", location: { root: { kind: "project" }, path: "gone1.mov" }, duration: "10", video, fingerprint: `fp2:${"1".repeat(64)}` },
      { op: "asset.add", id: "$a2", location: { root: { kind: "project" }, path: "gone2.mov" }, duration: "10", video, fingerprint: `fp2:${"2".repeat(64)}` },
      clip("$c1", "$a1", "0"),
      clip("$c2", "$a2", "5"),
    ]),
  );
  // Minted ids carry the device tag (spec 4 §4.9.1): `a1_<tag>`, `a2_<tag>`.
  const { $a1: a1, $a2: a2 } = JSON.parse(committed).bindings as Record<string, string>;
  const render = JSON.parse(await e.renderFacts(roots, "main", "tl1")) as RenderFacts;
  expect(render.resolution).toEqual({ width: expect.any(Number), height: expect.any(Number) });
  const template = packTemplate("av1-web");
  if (template === null) throw new Error("av1-web is in the formats pack");
  const facts: PreflightFacts = {
    template,
    purpose: "export",
    render,
    destination: { file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" }, freeBytes: 1e12, serverDataFreeBytes: 1e12 },
    proxies: [a1!],
  };
  const report = exportPreflight(facts);
  expect(report.refusals.map((r) => r.code)).toEqual(["ORIGINALS_MISSING"]);
  expect(report.refusals[0]?.details).toEqual({
    assets: [
      { asset: a1, reason: "missing", proxy: true },
      { asset: a2, reason: "missing" },
    ],
  });
  // The same facts again: the same report (pure).
  expect(exportPreflight(facts)).toEqual(report);

  const bad = thrown(() => exportPreflight({ ...facts, extra: 1 } as unknown as PreflightFacts));
  expect(bad.code).toBe("INVALID_REQUEST");
});
