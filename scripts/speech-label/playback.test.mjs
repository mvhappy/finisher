// The labelling page in real browsers (#847: the owner heard nothing for most marked words, and
// horizontal scrolling did not work). Each engine Playwright can launch here (Firefox, the
// owner's, then Chromium and WebKit) loads the page on a tone clip:
// - every play (a marked word of 60 to 400 ms, the gap, the view, the clip; 20 times each, some
//   replayed before the last one ends) starts one Web Audio source on a running context over the
//   right span, stops the one before, and the signal reaches the output (an analyser on it);
// - a wheel in line mode (Firefox), a mostly horizontal swipe, shift+wheel and the scrollbar move
//   the view by a sensible amount; zooming works; the picture is drawn at the screen's pixel size
//   and a click lands on the word drawn under it after scrolling and zooming.
// An engine that cannot launch is skipped, naming why; so is sound in Firefox on a host with no
// sound server (its audio context cannot run there; the view checks still run).
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { startServer } from "./serve.mjs";
import { fixtureRoot } from "../gate-helpers.mjs";

function playwright() {
  try {
    return createRequire(fileURLToPath(new URL("../../packages/preview/package.json", import.meta.url)))("@playwright/test");
  } catch {
    return undefined;
  }
}

const CLIP_MS = 6000;
/** A mono 16-bit PCM WAV of a 440 Hz tone at a quarter of full scale. */
function wav(ms, rate = 16000) {
  const n = Math.round((ms / 1000) * rate);
  const b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVE", 8);
  b.write("fmt ", 12); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34);
  b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(8192 * Math.sin((2 * Math.PI * 440 * i) / rate)), 44 + i * 2);
  return b;
}

function doc() {
  const clip = (id, speaker, half, text) => ({
    id, corpus: "librispeech", archive: "test-clean.tar.gz", file: `LibriSpeech/test-clean/${speaker}/1/${id}.flac`,
    sha256: "0".repeat(64), bytes: 1, speaker, durationMs: CLIP_MS, words: text.split(" ").length, text, half, role: "draw", order: 0,
  });
  return { seed: "test-seed", languages: { en: { clips: [clip("c1", "11", "select", "one two three four five six"), clip("c2", "22", "gate", "seven eight")] } } };
}

// Marked words of 60, 100, 150 and 400 ms, then two not marked yet.
const MARKS = [{ startMs: 500, endMs: 560 }, { startMs: 1000, endMs: 1100 }, { startMs: 1500, endMs: 1650 }, { startMs: 2000, endMs: 2400 }, {}, {}];

// Before the page's own script: each source start is recorded with its context's state and span,
// stops and ends are counted, and an analyser on every node that feeds the output records the
// loudest sample while each source plays.
function instrument(marks) {
  try { localStorage.setItem("speech-label:en:c1", JSON.stringify(marks)); } catch {}
  const log = (window.__sound = { starts: [], stops: 0 });
  const taps = new WeakMap();
  const tap = (ctx) => {
    if (taps.has(ctx)) return taps.get(ctx);
    const an = ctx.createAnalyser();
    an.fftSize = 512;
    const sink = ctx.createGain();
    sink.gain.value = 0;
    an.connect(sink);
    connect.call(sink, ctx.destination);
    const buf = new Float32Array(an.fftSize);
    const loop = () => {
      an.getFloatTimeDomainData(buf);
      let m = 0;
      for (let i = 0; i < buf.length; i++) m = Math.max(m, Math.abs(buf[i]));
      for (const s of log.starts) if (s.live) s.peak = Math.max(s.peak, m);
      setTimeout(loop, 5);
    };
    loop();
    taps.set(ctx, an);
    return an;
  };
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (dest, ...rest) {
    const out = connect.call(this, dest, ...rest);
    if (typeof AudioDestinationNode !== "undefined" && dest instanceof AudioDestinationNode) connect.call(this, tap(this.context));
    return out;
  };
  const start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (when = 0, offset = 0, duration) {
    const rec = { state: this.context.state, offset, duration, peak: 0, live: true };
    for (const s of log.starts) if (s.live) s.overlap = true;
    log.starts.push(rec);
    this.__rec = rec;
    this.addEventListener("ended", () => { rec.live = false; });
    return start.call(this, when, offset, duration);
  };
  const stop = AudioBufferSourceNode.prototype.stop;
  AudioBufferSourceNode.prototype.stop = function (...a) { log.stops++; if (this.__rec) this.__rec.live = false; return stop.apply(this, a); };
}

const ENGINES = [
  ["firefox", { firefoxUserPrefs: { "media.autoplay.default": 1 } }], // block autoplay, as a fresh profile does
  ["chromium", { args: ["--autoplay-policy=user-gesture-required"] }],
  ["webkit", {}],
];

async function open(t, name, launch, contextOpts = {}) {
  const pw = playwright();
  if (!pw) return t.skip("@playwright/test is not installed (pnpm install)");
  let browser;
  try {
    browser = await pw[name].launch({ ...launch, env: process.env });
  } catch (e) {
    return t.skip(`${name} cannot start here: ${String(e.message).replace(/[║╔╗╚╝═]/g, "").split("\n").map((l) => l.trim()).filter(Boolean).slice(1, 3).join(" ")}`);
  }
  t.after(() => browser.close());
  const root = fixtureRoot({});
  writeFileSync(join(root, "c1.wav"), wav(CLIP_MS));
  writeFileSync(join(root, "c2.wav"), Buffer.from("not audio at all"));
  const s = await startServer({ root, lang: "en", doc: doc(), files: new Map([["c1", join(root, "c1.wav")], ["c2", join(root, "c2.wav")]]), toolVersion: "test" });
  t.after(() => s.close());
  const context = await browser.newContext({ viewport: { width: 1200, height: 800 }, ...contextOpts });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, [], "no script error on the page"));
  await page.addInitScript(instrument, MARKS);
  await page.goto(`http://127.0.0.1:${s.port}/?token=${s.token}`);
  await page.waitForFunction(() => document.getElementById("clipname").textContent === "c1" && /^sound: ready/.test(document.getElementById("sound").textContent));
  return page;
}

const viewOf = async (page) => (await page.getAttribute("#view", "data-ms")).split("-").map(Number);

for (const [name, launch] of ENGINES) {
  test(`every_play_sounds_${name}`, async (t) => {
    const page = await open(t, name, launch);
    if (!page) return;
    const starts = () => page.evaluate(() => window.__sound.starts.map(({ state, offset, duration, peak, overlap }) => ({ state, offset, duration, peak, overlap })));
    assert.deepEqual(await starts(), [], "nothing plays before a gesture");
    await page.click("#keys"); // the first gesture, on nothing that plays
    // Firefox runs a context only with a sound device: none on a bare build host.
    const running = await page.waitForFunction(() => /audio running/.test(document.getElementById("sound").textContent), null, { timeout: 5000 }).then(() => true, () => false);
    if (!running && name === "firefox" && /audio suspended/.test(await page.textContent("#sound"))) return t.skip(`firefox has no sound output here: ${await page.textContent("#sound")}`);
    assert.ok(running, `the audio context runs after a click: ${await page.textContent("#sound")}`);

    const plays = []; // [what, offset s, duration s, cut short on purpose]
    const played = async (what, a, b, wait) => {
      plays.push([what, a / 1000, (b - a) / 1000, wait !== undefined && wait < b - a]);
      await page.waitForFunction((n) => window.__sound.starts.length === n, plays.length, { timeout: 3000 });
      await page.waitForTimeout(wait ?? b - a + 150);
    };
    const press = async (key, what, a, b, wait) => { await page.keyboard.press(key); await played(what, a, b, wait); };
    const around = (a, b) => [Math.max(0, a - 150), Math.min(CLIP_MS, b + 150)]; // "context" on
    for (let w = 0; w < 4; w++) {
      const { startMs: a, endMs: b } = MARKS[w];
      await page.click(`#words span >> nth=${w}`); // clicking a marked word plays it
      await played(`word ${w + 1} clicked`, ...around(a, b));
      for (let i = 0; i < 20; i++) {
        if (i === 10) await page.click("#context"); // the second ten without context: the marks alone
        const [x, y] = i < 10 ? around(a, b) : [a, b];
        await press(" ", `word ${w + 1} (${b - a} ms) #${i + 1}${i < 10 ? " in context" : ""}`, x, y, i % 5 === 4 ? 15 : undefined); // every fifth: replayed at once
      }
      await page.click("#context");
    }
    await page.waitForTimeout(500);
    const [va, vb] = await viewOf(page);
    for (let i = 0; i < 20; i++) await press("v", `view #${i + 1}`, va, vb, i === 19 ? 400 : 120);
    for (let i = 0; i < 20; i++) await press("p", `clip #${i + 1}`, 0, CLIP_MS, i === 19 ? 400 : 120);
    for (let i = 0; i < 20; i++) await press("g", `gap #${i + 1}`, 1650, 2000, 450); // word 4 is current: after word 3, before it
    await page.keyboard.press("Escape");
    await page.waitForTimeout(100);

    const got = await starts();
    assert.equal(got.length, plays.length, "one source per play");
    got.forEach((g, i) => {
      const [what, offset, duration, cut] = plays[i];
      assert.equal(g.state, "running", `${what}: started on a running context`);
      assert.ok(Math.abs(g.offset - offset) < 0.002 && Math.abs(g.duration - duration) < 0.002, `${what}: plays ${offset}+${duration} s, not ${g.offset}+${g.duration}`);
      assert.ok(!g.overlap, `${what}: the play before it was stopped first`);
      if (!cut) assert.ok(g.peak > 0.05, `${what}: reaches the output (peak ${g.peak.toFixed(3)})`);
    });
    assert.match(await page.textContent("#sound"), /^sound: ready.*audio running/);
  });

  test(`scrolls_and_zooms_${name}`, async (t) => {
    const page = await open(t, name, launch, { deviceScaleFactor: 2 });
    if (!page) return;
    // Drawn at the screen's pixel size, not stretched.
    const size = await page.evaluate(() => { const c = document.getElementById("wave"); return { w: c.width, h: c.height, cw: c.clientWidth, ch: c.clientHeight }; });
    assert.equal(size.ch, 140, "the waveform keeps its height");
    assert.ok(Math.abs(size.w - size.cw * 2) <= 1 && Math.abs(size.h - size.ch * 2) <= 1, `backing store at 2× (${JSON.stringify(size)})`);
    const width = size.cw;
    const wheel = (init) => page.dispatchEvent("#wave", "wheel", { bubbles: true, cancelable: true, deltaX: 0, deltaY: 0, deltaMode: 0, ...init });
    const moved = async (fn) => { const [a0, b0] = await viewOf(page); await fn(); await page.waitForTimeout(50); const [a1, b1] = await viewOf(page); return { by: a1 - a0, span: b1 - a1, was: b0 - a0 }; };
    const px = (p, span) => (p / width) * span;

    let m = await moved(() => wheel({ deltaMode: 1, deltaY: 3 }));
    assert.ok(Math.abs(m.by - px(48, m.span)) < 3, `a line-mode wheel step moves 48 px worth (${m.by} ms of ${m.span})`);
    m = await moved(() => wheel({ deltaX: 40, deltaY: 4 }));
    assert.ok(Math.abs(m.by - px(40, m.span)) < 3, `a mostly horizontal swipe moves by its horizontal part (${m.by} ms)`);
    m = await moved(() => wheel({ deltaMode: 1, deltaX: -3, shiftKey: true }));
    assert.ok(Math.abs(m.by + px(48, m.span)) < 3, `Firefox's shift+wheel moves back (${m.by} ms)`);
    m = await moved(() => wheel({ deltaY: 100, shiftKey: true }));
    assert.ok(Math.abs(m.by - px(100, m.span)) < 3, `Chromium's shift+wheel moves on (${m.by} ms)`);
    await page.mouse.move(400, 100);
    m = await moved(() => page.mouse.wheel(0, 120));
    assert.ok(m.by > m.span * 0.03, `a real wheel step moves the view (${m.by} ms of ${m.span})`);

    // The scrollbar under the picture moves the view, and follows it.
    const sb = await page.evaluate(() => { const s = document.getElementById("scroller"); return { max: s.scrollWidth - s.clientWidth }; });
    assert.ok(sb.max > 0, "the scrollbar can move");
    m = await moved(() => page.evaluate(() => { const s = document.getElementById("scroller"); s.scrollLeft = s.scrollWidth - s.clientWidth; s.dispatchEvent(new Event("scroll")); }));
    const [a2, b2] = await viewOf(page);
    assert.ok(Math.abs(b2 - CLIP_MS) <= 5, `the scrollbar at its end shows the clip's end (${a2}-${b2})`);
    await page.click("#zoomout"); await page.click("#zoomout");
    const [a3, b3] = await viewOf(page);
    assert.ok(a3 === 0 && Math.abs(b3 - CLIP_MS) <= 5, `zoomed out to the whole clip (${a3}-${b3})`);
    m = await moved(() => wheel({ deltaY: -200, ctrlKey: true, clientX: 0, clientY: 0 }));
    assert.ok(m.span < m.was * 0.8, `ctrl+wheel zooms in (${m.was} → ${m.span} ms)`);
    for (let i = 0; i < 3; i++) await page.click("#zoomin");

    // After scrolling and zooming, a click lands on the word drawn under it: bring word 3 into view
    // with the scrollbar, click inside it, and it becomes the current word.
    await page.evaluate(() => { const s = document.getElementById("scroller"); s.scrollLeft = 0; s.dispatchEvent(new Event("scroll")); });
    await page.click("#words span >> nth=0");
    for (let step = 0; step < 40; step++) {
      const [a, b] = await viewOf(page);
      if (a <= 1500 && b >= 1650) break;
      await wheel({ deltaX: 60 });
    }
    const [a, b] = await viewOf(page);
    assert.ok(a <= 1500 && b >= 1650, `word 3 is in view (${a}-${b})`);
    const box = await page.locator("#wave").boundingBox();
    await page.mouse.click(box.x + ((1575 - a) / (b - a)) * box.width, box.y + 70);
    assert.match(await page.getAttribute("#words span >> nth=2", "class"), /\bcur\b/, "the click selected word 3");
  });
}
