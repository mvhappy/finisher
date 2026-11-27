// 6F Task 18: T2 (spec §13.2, Decision 20) and the pair lock (Decision 21). Native thorvg (the
// tag `third_party/native.json` pins) draws the generated corpus (`fin-graphics`'
// `lottie::t2`, made by the `t2_native` example: nothing is downloaded or committed); the shipped
// dotlottie-web draws the same cases in the page (`t2-rows.ts`, its raw buffer, never a canvas
// read); `t2_native compare` compares in straight RGBA (owner, 2026-11-27): the native frames
// are un-premultiplied with thorvg's own rule, the browser's straight buffers are taken as they
// are, PSNR over all four channels. The gate: **every frame ≥ 60 dB** (Owner question 2); the
// report also records whether every frame is byte-identical.
// Until it passes, client Lottie stays off (`lottie/client.json`) and preview draws Lottie layers
// from server rasters. dotlottie-web's renderer is CPU wasm, so the browser side does not depend
// on the shell or OS: the rows run in Chromium only.
//
// A cold build of the example can outlast the test: build it first
// (`cargo build --release -p fin-graphics --example t2_native --features testing,lottie`).
// `FIN_T2_KEEP=1` keeps the frames (about 3 GB) for a look; otherwise they are removed.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import type {} from "../harness.ts";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import type { T2Case } from "../t2-rows.ts";
import { expect, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const OUT = join(checkoutTarget(), "t2");
const NATIVE = join(OUT, "native");
const WEB = join(OUT, "web");
const THRESHOLD_DB = 60;

const readJson = <T>(rel: string): T => JSON.parse(readFileSync(join(repo, rel), "utf8")) as T;

interface Manifest {
  corpusVersion: number;
  thorvg: string;
  cases: Array<T2Case & { template: string; pass: string; label: string; features: string[] }>;
}
interface Report {
  frames: number;
  minPsnrDb: number | null;
  identical: number;
  pixelIdentical: boolean;
  pass: boolean;
  corpusVersion: number;
  features: Record<string, { minPsnrDb: number | null; maxDelta: number; failing: number }>;
  failing: Array<{ name: string; features: string[]; psnrDb: number; maxDelta: number; over2Share: number }>;
}
interface Lock {
  native: { tag: string; commit: string };
  dotlottieWeb: { version: string; thorvgCommit: string; dotlottieRsCommit: string };
  measured: { minPsnrDb: number | null; frames: number; date: string; corpusVersion: number };
}

const LOCK = "third_party/lottie-pair.json";

test.describe("t2", () => {
  test.skip(({ shell }) => shell !== "chromium", "T2's browser side is dotlottie-web's CPU wasm renderer: measured once, in Chromium");

  test("pair_lock_matches_pins", () => {
    const gate = spawnSync(process.execPath, [join(repo, "scripts/check-lottie-pair.mjs")], { cwd: repo, encoding: "utf8" });
    expect(gate.status, `check-lottie-pair.mjs:\n${gate.stdout}${gate.stderr}`).toBe(0);
    const client = readJson<{ enabled: boolean }>("packages/preview/src/lottie/client.json");
    if (!existsSync(join(repo, LOCK))) {
      expect(client.enabled, "client Lottie is on without a measured pair").toBe(false);
      return;
    }
    // The lock names exactly what is pinned on both sides and the corpus it measured.
    const lock = readJson<Lock>(LOCK);
    const thorvg = readJson<{ libraries: Array<{ name: string; tag?: string; commit?: string }> }>("third_party/native.json").libraries.find((l) => l.name === "thorvg");
    expect(lock.native).toEqual({ tag: thorvg?.tag, commit: thorvg?.commit });
    const pkg = readJson<{ dependencies: Record<string, string> }>("packages/preview/package.json");
    const tools = readJson<{ dotlottieWeb: { version: string; thorvgCommit: string; dotlottieRsCommit: string } }>("third_party/preview-tools.json");
    expect(lock.dotlottieWeb).toEqual({ version: pkg.dependencies["@lottiefiles/dotlottie-web"], thorvgCommit: tools.dotlottieWeb.thorvgCommit, dotlottieRsCommit: tools.dotlottieWeb.dotlottieRsCommit });
    expect(tools.dotlottieWeb.version).toBe(lock.dotlottieWeb.version);
    expect(lock.measured.corpusVersion).toBe(readJson<{ version: number }>("crates/fin-graphics/src/lottie/t2-corpus.json").version);
    expect(lock.measured.minPsnrDb === null || lock.measured.minPsnrDb >= THRESHOLD_DB).toBe(true);
  });

  test("t2_parity", async ({ opened }, info) => {
    test.setTimeout(2_400_000);
    const page = opened.page;
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(WEB, { recursive: true });
    try {
      execFileSync("cargo", ["run", "-q", "--release", "-p", "fin-graphics", "--example", "t2_native", "--features", "testing,lottie", "--", NATIVE], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 1_800_000 });
      const manifest = JSON.parse(readFileSync(join(NATIVE, "manifest.json"), "utf8")) as Manifest;
      await page.route("**/harness/t2/**", (route) => {
        const path = join(NATIVE, basename(new URL(route.request().url()).pathname));
        if (!/\.json$/.test(path) || !existsSync(path)) return route.fulfill({ status: 404 });
        return route.fulfill({ status: 200, body: readFileSync(path), contentType: "application/json" });
      });
      await page.route("**/harness/t2-out/**", (route) => {
        const name = basename(new URL(route.request().url()).pathname);
        writeFileSync(join(WEB, name), gunzipSync(route.request().postDataBuffer()!));
        return route.fulfill({ status: 204 });
      });
      // Decision 20 (2): the pinned version exposes its raw buffer, straight (un-premultiplied).
      expect(await page.evaluate(() => window.__harness.t2.bufferProbe())).toEqual([255, 0, 0, 128]);
      const passes = new Map<string, T2Case[]>();
      for (const c of manifest.cases) {
        const k = `${c.json}|${c.slots}`;
        passes.set(k, [...(passes.get(k) ?? []), { name: c.name, json: c.json, slots: c.slots, frame: c.frame, width: c.width, height: c.height }]);
      }
      let drawn = 0;
      for (const cases of passes.values()) drawn += (await page.evaluate((cs) => window.__harness.t2.drawPass(cs), cases)).drawn;
      expect(drawn).toBe(manifest.cases.length);
      const compared = spawnSync("cargo", ["run", "-q", "--release", "-p", "fin-graphics", "--example", "t2_native", "--features", "testing,lottie", "--", "compare", NATIVE, WEB], { cwd: repo, encoding: "utf8", timeout: 1_800_000 });
      expect(compared.status, `t2_native compare:\n${compared.stdout}${compared.stderr}`).toBe(0);
      const report = JSON.parse(readFileSync(join(WEB, "report.json"), "utf8")) as Report;
      const summary = { frames: report.frames, minPsnrDb: report.minPsnrDb, identical: report.identical, pixelIdentical: report.pixelIdentical, thorvg: manifest.thorvg, corpusVersion: report.corpusVersion, features: report.features, failing: report.failing };
      info.annotations.push({ type: "t2", description: JSON.stringify(summary) });
      console.log(`t2_parity: ${JSON.stringify(summary, null, 1)}`);
      expect(report.frames).toBe(manifest.cases.length);
      expect(report.failing, `T2 frames under ${THRESHOLD_DB} dB (Decision 20 (4): keep client Lottie off, Owner question 1)`).toEqual([]);
      expect(report.pass).toBe(true);
      // A lock records this very measurement: the corpus and frame count it measured.
      if (existsSync(join(repo, LOCK))) {
        const lock = readJson<Lock>(LOCK);
        expect([lock.measured.corpusVersion, lock.measured.frames]).toEqual([manifest.corpusVersion, report.frames]);
      }
    } finally {
      if (process.env.FIN_T2_KEEP !== "1") rmSync(OUT, { recursive: true, force: true });
    }
  });
});
