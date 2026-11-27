import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";
import type { MakePlayer, PlayerLike } from "../src/lottie/slots.ts";
import { engineOf, type LottieEngine, LottieWorker, type Reply, serveLottie } from "../src/lottie/worker.ts";

// The Lottie worker's slot and frame logic (6F Task 17, Decision 19) on the real engines: the
// main wasm build (`node scripts/build-wasm.mjs`; skipped with a notice where nobody ran it,
// `FIN_REQUIRE_WASM=1` fails instead) and dotlottie-web 0.82.1's software renderer, both under
// Node. The golden (`crates/fin-wasm/tests/golden/lottie.json`) is what the look's worker builds
// for the same template and plans (checked natively by `tests/lottie_frame.rs`).

const dist = process.env.FIN_WASM_DIR ?? join(import.meta.dirname, "..", "dist", "wasm");
const required = process.env.FIN_REQUIRE_WASM === "1";
const built = existsSync(join(dist, "fin_wasm.js")) && existsSync(join(dist, "fin_wasm_bg.wasm"));
if (!built && !required) console.warn(`@finisher/preview: ${dist} has no wasm build: skipping the Lottie rows (run \`node scripts/build-wasm.mjs\`; FIN_REQUIRE_WASM=1 fails instead)`);
const run = it.skipIf(!built && !required);

interface GoldenCase {
  name: string;
  graphic: string;
  scale: number;
  raster: { width: number; height: number };
  display: { width: number; height: number };
  slotDoc: string | null;
  frames: [number, number][];
}
interface Golden {
  archive: string;
  images: Record<string, string>;
  cases: GoldenCase[];
}
const golden = JSON.parse(readFileSync(join(import.meta.dirname, "../../../crates/fin-wasm/tests/golden/lottie.json"), "utf8")) as Golden;
const b64 = (s: string) => new Uint8Array(Buffer.from(s, "base64"));
const archive = b64(golden.archive);
const images: [string, Uint8Array][] = Object.entries(golden.images).map(([k, v]) => [k, b64(v)]);

/** What one player was asked to do. */
interface Seen {
  surface: { width: number; height: number };
  loads: Record<string, unknown>[];
  slots: unknown[];
  clears: number;
  frames: number[];
}

let engine: LottieEngine;
const players: Seen[] = [];

beforeAll(async () => {
  if (!built) return;
  const glue = (await import(pathToFileURL(join(dist, "fin_wasm.js")).href)) as Parameters<typeof engineOf>[0] & { initSync(o: { module: Uint8Array }): unknown };
  glue.initSync({ module: readFileSync(join(dist, "fin_wasm_bg.wasm")) });
  const dlDir = dirname(createRequire(import.meta.url).resolve("@lottiefiles/dotlottie-web"));
  const dl = (await import(pathToFileURL(join(dlDir, "index.js")).href)) as { DotLottie: Parameters<typeof engineOf>[1] };
  dl.DotLottie.setWasmUrl(`data:application/wasm;base64,${readFileSync(join(dlDir, "dotlottie-player.wasm")).toString("base64")}`);
  const real = engineOf(glue, dl.DotLottie);
  // The real player, watched: every call goes through to dotlottie-web.
  const watched: MakePlayer = (surface, config) => {
    const p = real.player(surface, config);
    const seen: Seen = { surface, loads: [config], slots: [], clears: 0, frames: [] };
    players.push(seen);
    return new Proxy(p, {
      get(t, k) {
        const v = Reflect.get(t, k, t) as unknown;
        if (typeof v !== "function") return v;
        return (...a: unknown[]) => {
          if (k === "load") seen.loads.push(a[0] as Record<string, unknown>);
          if (k === "setSlots") seen.slots.push(a[0]);
          if (k === "clearSlots") seen.clears++;
          if (k === "setFrame") seen.frames.push(a[0] as number);
          return (v as (...x: unknown[]) => unknown).apply(t, a);
        };
      },
    }) as PlayerLike;
  };
  engine = { ...real, player: watched };
});

const draw = async (w: LottieWorker, c: GoldenCase, id = 1): Promise<Reply> => w.draw({ id, template: { key: "t", verdict: engine.blake3(archive), bytes: archive }, draw: { graphic: c.graphic, scale: c.scale, pins: "{}", images, checked: { side: 8192 } } });

/** The straight RGBA pixel at template point (x, y) of a frame of raster `r` over display `d`. */
const px = (rgba: Uint8Array, r: GoldenCase["raster"], d: GoldenCase["display"], x: number, y: number) => {
  const i = (Math.floor((y * r.height) / d.height) * r.width + Math.floor((x * r.width) / d.width)) * 4;
  return [...rgba.subarray(i, i + 4)];
};

describe("the Lottie worker", () => {
  // Task 9: a refusal from past the size gate (#238) says so (`pastGate`), one of the gate does not,
  // so the compositor provider counts only draws that got past it.
  run("a_refusal_past_the_size_gate_is_tagged", async () => {
    const w = new LottieWorker(engine);
    const c = golden.cases[0] as GoldenCase;
    const at = (checked: { side: number }, imgs: [string, Uint8Array][], id: number) => w.draw({ id, template: { key: "t", verdict: engine.blake3(archive), bytes: archive }, draw: { graphic: c.graphic, scale: c.scale, pins: "{}", images: imgs, checked } });
    const gate = await at({ side: 0 }, images, 1);
    expect(gate.ok).toBe(false);
    if (!gate.ok) {
      expect(gate.error.code).toMatch(/^TEMPLATE_/);
      expect(gate.error.pastGate).toBeUndefined();
    }
    // Past the gate: an image slot whose bytes were not sent is the frame's own refusal.
    const past = await at({ side: 8192 }, [], 2);
    expect(past.ok, JSON.stringify(past)).toBe(false);
    if (!past.ok) expect(past.error.pastGate).toBe(true);
  });

  run("slot_json_equals_native", async () => {
    expect(built, `${dist} has no wasm build (FIN_REQUIRE_WASM=1)`).toBe(true);
    players.length = 0;
    const w = new LottieWorker(engine);
    for (const [i, c] of golden.cases.entries()) {
      const r = await draw(w, c, i);
      expect(r.ok, `${c.name}: ${JSON.stringify(r)}`).toBe(true);
      if (!r.ok) continue;
      // The frame drawn is the look's frame for the template's 45 frames.
      expect(r.frame.frame, c.name).toBe(c.frames[0]?.[1]);
      expect(players[0]?.frames.at(-1), c.name).toBe(r.frame.frame);
    }
    const seen = players[0];
    expect(players).toHaveLength(1);
    // Each document applied is the one the look's worker builds, value for value, in order (each
    // case's scale is another raster, so the template was loaded again for it, as the look's key
    // names the scale; after a load the document is applied again, or cleared when the plan binds
    // nothing, as the look's worker does).
    const docs = golden.cases.map((c) => c.slotDoc).filter((d): d is string => d !== null);
    expect(seen?.slots).toEqual(docs.map((d) => JSON.parse(d)));
    expect(docs.length).toBe(golden.cases.length - 1);
    expect([seen?.loads.length, seen?.clears]).toEqual([golden.cases.length, 1]);
    // At one raster, a plan that binds nothing after one that did clears back to the template's own.
    const last = golden.cases.at(-1) as GoldenCase;
    const before = { ...(golden.cases[0] as GoldenCase), scale: last.scale };
    expect((await draw(w, before)).ok).toBe(true);
    expect((await draw(w, last)).ok).toBe(true);
    expect([seen?.loads.length, seen?.clears, seen?.slots.length]).toEqual([golden.cases.length, 2, docs.length + 1]);
    // A changed document steps off the frame and back (thorvg skips the frame it is on).
    expect(seen?.frames.slice(0, 2)).toEqual([(golden.cases[0]?.frames[0]?.[1] ?? 0) + 0.5, golden.cases[0]?.frames[0]?.[1]]);
  });

  run("slots_reach_the_pixels", async () => {
    const w = new LottieWorker(engine);
    const [all, colour] = golden.cases as [GoldenCase, GoldenCase];
    const a = await draw(w, all);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    // `accent` [0, 0.5, 1] at `fade` 40 % on the rectangle moved to `pos` (30, 70): straight RGBA.
    const [r, g, b, al] = px(a.frame.rgba, all.raster, all.display, 30, 70) as [number, number, number, number];
    expect([r, b]).toEqual([0, 255]);
    expect(Math.abs(g - 128)).toBeLessThanOrEqual(1);
    expect(Math.abs(al - 102)).toBeLessThanOrEqual(1);
    // The rectangle's default place (80, 45) is empty now.
    expect(px(a.frame.rgba, all.raster, all.display, 80, 45)[3]).toBe(0);
    const c = await draw(w, colour);
    expect(c.ok && px(c.frame.rgba, colour.raster, colour.display, 80, 45)).toEqual([64, 191, 32, 255]);
  });

  run("render_size_from_ladder_not_rect", async () => {
    players.length = 0;
    const w = new LottieWorker(engine);
    for (const c of golden.cases) {
      const r = await draw(w, c);
      expect(r.ok && [r.frame.width, r.frame.height, r.frame.rgba.length, r.frame.display]).toEqual([c.raster.width, c.raster.height, c.raster.width * c.raster.height * 4, c.display]);
      // The player draws on a plain surface of exactly the ladder size: no element, no rect.
      const s = players[0]?.surface as Record<string, unknown>;
      expect({ width: s.width, height: s.height }).toEqual(c.raster);
      expect(Object.keys(s).sort()).toEqual(["height", "width"]);
    }
    // Sized by the config, never by a device pixel ratio or an element's size.
    expect(players[0]?.loads[0]).toMatchObject({ autoplay: false, layout: { fit: "fill", align: [0, 0] }, renderConfig: { devicePixelRatio: 1, autoResize: false } });
    // A template loads again only when its texts' key changes, which names the raster's scale (the
    // look's key): one load per case here, none for a repeat.
    expect(players[0]?.loads).toHaveLength(golden.cases.length);
    expect((await draw(w, golden.cases.at(-1) as GoldenCase)).ok).toBe(true);
    expect(players[0]?.loads).toHaveLength(golden.cases.length);
  });

  run("refusals_are_answers", async () => {
    const posted: unknown[] = [];
    const scope = { onmessage: null as ((e: { data: unknown }) => void) | null, postMessage: (m: unknown) => posted.push(m) };
    serveLottie(scope, async () => engine);
    scope.onmessage?.({ data: { init: true } });
    const c = golden.cases[0] as GoldenCase;
    scope.onmessage?.({ data: { id: 1, template: { key: "k" }, draw: { graphic: c.graphic, scale: 1, pins: "{}", checked: { side: 256 } } } });
    const bad = new TextEncoder().encode("{}");
    scope.onmessage?.({ data: { id: 2, template: { key: "bad", verdict: engine.blake3(bad), bytes: bad }, draw: { graphic: c.graphic, scale: 1, pins: "{}", checked: { side: 256 } } } });
    scope.onmessage?.({ data: { id: 3, template: { key: "k", verdict: engine.blake3(archive), bytes: archive }, draw: { graphic: c.graphic, scale: 1, pins: "{}", checked: { side: 256 } } } });
    // The look's rule: no verdict, or a verdict of other bytes, never loads.
    scope.onmessage?.({ data: { id: 4, template: { key: "n", bytes: archive }, draw: { graphic: c.graphic, scale: 1, pins: "{}", checked: { side: 256 } } } });
    scope.onmessage?.({ data: { id: 5, template: { key: "o", verdict: engine.blake3(bad), bytes: archive }, draw: { graphic: c.graphic, scale: 1, pins: "{}", checked: { side: 256 } } } });
    // A raster of a class the pass does not cover: the look's size gate.
    scope.onmessage?.({ data: { id: 6, template: { key: "k" }, draw: { graphic: c.graphic, scale: 4, pins: "{}", images, checked: { side: 256 } } } });
    await expect.poll(() => posted.length).toBe(7);
    expect(posted[0]).toEqual({ ready: true });
    expect(posted[1]).toMatchObject({ id: 1, ok: false, error: { code: "INTERNAL", details: { reason: "noTemplate" } } });
    expect(posted[2]).toMatchObject({ id: 2, ok: false, error: { code: "UNSUPPORTED_CONTAINER" } });
    // An image slot whose asset was not sent: the look's ORIGINALS_MISSING.
    expect(posted[3]).toMatchObject({ id: 3, ok: false, error: { code: "ORIGINALS_MISSING", details: { asset: "img1", reason: "missing" } } });
    expect(posted[4]).toMatchObject({ id: 4, ok: false, error: { code: "TEMPLATE_UNCHECKED", details: { reason: "noVerdict", retryable: true } } });
    expect(posted[5]).toMatchObject({ id: 5, ok: false, error: { code: "TEMPLATE_UNCHECKED", details: { reason: "otherBytes", retryable: false } } });
    expect(posted[6]).toMatchObject({ id: 6, ok: false, error: { code: "TEMPLATE_UNCHECKED", details: { reason: "sizeUnchecked", side: 1024, retryable: true } } });
  });
});
