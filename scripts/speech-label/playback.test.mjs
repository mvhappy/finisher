// The labelling page in real browsers (#847: the owner heard nothing for most marked words, and
// horizontal scrolling did not work). Each engine Playwright can launch here (Firefox, the
// owner's, then Chromium and WebKit) loads the page on a noise clip:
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
import { mkdirSync, writeFileSync } from "node:fs";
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
/** A mono 16-bit PCM WAV of seeded noise at up to a quarter of full scale: no stretch repeats,
 * so a span played from the wrong place cannot match the right one. */
function wav(ms, rate = 16000) {
  const n = Math.round((ms / 1000) * rate);
  const b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVE", 8);
  b.write("fmt ", 12); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34);
  b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  let x = 12345;
  for (let i = 0; i < n; i++) { x = (Math.imul(x, 1103515245) + 12345) >>> 0; b.writeInt16LE((x >>> 16) % 16384 - 8192, 44 + i * 2); }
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
  if (marks) try { localStorage.setItem("speech-label:en:c1", JSON.stringify(marks)); } catch {}
  const log = (window.__sound = { starts: [], stops: 0, buffers: [] });
  // Every buffer handed to a source, as it is handed: seen even where the context cannot run.
  const bufDesc = Object.getOwnPropertyDescriptor(AudioBufferSourceNode.prototype, "buffer");
  Object.defineProperty(AudioBufferSourceNode.prototype, "buffer", {
    ...bufDesc,
    set(b) { if (b) log.buffers.push({ sr: b.sampleRate, data: b.getChannelData(0).slice() }); bufDesc.set.call(this, b); },
  });
  const taps = new WeakMap();
  const tap = (ctx) => {
    if (taps.has(ctx)) return taps.get(ctx);
    const an = ctx.createAnalyser();
    an.fftSize = 4096; // ~85 ms: a word is still seen if a poll comes late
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
    // on: playing (cleared at once when stopped or ended); live: still collecting its peak.
    const b = this.buffer, d = b.getChannelData(0), rate = this.playbackRate.value;
    const z = Math.round(0.25 * rate * b.sampleRate); // the silent lead-in, 250 ms heard
    let lead = 0;
    for (let i = 0; i < Math.min(z, d.length); i++) lead += d[i] * d[i];
    const rec = { state: this.context.state, rate, offset, duration, sr: b.sampleRate, len: d.length, z, leadRms: Math.sqrt(lead / Math.max(1, z)), body: d.slice(z), peak: 0, live: true, on: true };
    for (const s of log.starts) if (s.on) s.overlap = true;
    log.starts.push(rec);
    this.__rec = rec;
    this.addEventListener("ended", () => { rec.on = false; setTimeout(() => { rec.live = false; }, 60); });
    return start.call(this, when, offset, duration);
  };
  const stop = AudioBufferSourceNode.prototype.stop;
  AudioBufferSourceNode.prototype.stop = function (...a) { log.stops++; if (this.__rec) this.__rec.live = this.__rec.on = false; return stop.apply(this, a); };
}

// SPEECH_LABEL_PLAY_REPS: how often each play is repeated (6 by default; the #847 pass ran 20).
const REPS = Math.max(6, Number(process.env.SPEECH_LABEL_PLAY_REPS) || 6);

/** Whether Firefox has a sound device here: a context it may start without a gesture runs. */
async function firefoxHasSound(pw) {
  const b = await pw.firefox.launch({ firefoxUserPrefs: { "media.autoplay.default": 0 }, env: process.env });
  try {
    const page = await b.newPage();
    return await page.evaluate(() => new Promise((r) => { const c = new AudioContext(); c.resume(); setTimeout(() => r(c.state === "running"), 3000); }));
  } finally {
    await b.close();
  }
}

const ENGINES = [
  ["firefox", { firefoxUserPrefs: { "media.autoplay.default": 1 } }], // block autoplay, as a fresh profile does
  ["chromium", { args: ["--autoplay-policy=user-gesture-required"] }],
  ["webkit", {}],
];

async function open(t, name, launch, contextOpts = {}, { marks = MARKS, seed } = {}) {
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
  if (seed) {
    mkdirSync(join(root, "testdata/speech-gate/seeds/en"), { recursive: true });
    writeFileSync(join(root, "testdata/speech-gate/seeds/en/c1.json"), JSON.stringify(seed));
  }
  const s = await startServer({ root, lang: "en", doc: doc(), files: new Map([["c1", join(root, "c1.wav")], ["c2", join(root, "c2.wav")]]), toolVersion: "test" });
  t.after(() => s.close());
  const context = await browser.newContext({ viewport: { width: 1200, height: 800 }, ...contextOpts });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, [], "no script error on the page"));
  await page.addInitScript(instrument, marks);
  await page.goto(`http://127.0.0.1:${s.port}/?token=${s.token}`);
  await page.waitForFunction(() => document.getElementById("clipname").textContent === "c1" && /^sound: ready/.test(document.getElementById("sound").textContent));
  return page;
}

/** For each buffer a source was given, against the clip decoded as the page decodes it: the RMS of
 * its first 250 ms (heard, at `rate`), its length after them and the largest difference from the
 * clip's own samples over `[offset s, duration s]`. */
const exactSpans = (page, spans) => page.evaluate(async (spans) => {
  const r = await fetch("/api/audio/c1", { headers: { "x-label-token": document.querySelector('meta[name="label-token"]').content } });
  const ref = (await new OfflineAudioContext(1, 1, 48000).decodeAudioData(await r.arrayBuffer())).getChannelData(0);
  return window.__sound.buffers.map((b, i) => {
    const [a, d] = spans[i], z = b.data.length - Math.round((a + d) * b.sr) + Math.round(a * b.sr), i0 = Math.round(a * b.sr);
    let lead = 0, m = 0;
    for (let k = 0; k < z; k++) lead += b.data[k] * b.data[k];
    for (let k = z; k < b.data.length; k++) m = Math.max(m, Math.abs(b.data[k] - ref[i0 + k - z]));
    return { sr: b.sr, len: b.data.length, z, leadRms: Math.sqrt(lead / Math.max(1, z)), diff: m };
  });
}, spans);
function checkSpan(r, what, rate) {
  assert.ok(Math.abs(r.z / r.sr - 0.25 * rate) < 1.5 / r.sr, `${what}: 250 ms of lead-in, heard (${r.z / r.sr / rate} s)`);
  assert.equal(r.leadRms, 0, `${what}: the lead-in is exact silence`);
  assert.ok(r.diff < 1e-6, `${what}: then exactly the span's own samples (differs by ${r.diff})`);
}

const viewOf = async (page) => (await page.getAttribute("#view", "data-ms")).split("-").map(Number);

for (const [name, launch] of ENGINES) {
  test(`every_play_sounds_${name}`, async (t) => {
    const page = await open(t, name, launch);
    if (!page) return;
    const starts = () => page.evaluate(() => window.__sound.starts.map(({ state, rate, offset, duration, sr, len, z, leadRms, peak, overlap }) => ({ state, rate, offset, duration, sr, len, z, leadRms, peak, overlap })));
    assert.deepEqual(await starts(), [], "nothing plays before a gesture");
    await page.click("#keys"); // the first gesture, on nothing that plays
    // Firefox runs a context only with a sound device (none on a bare build host): skipped only if
    // a context it may start freely does not run either, so a broken wake-up is not hidden.
    const running = await page.waitForFunction(() => /audio running/.test(document.getElementById("sound").textContent), null, { timeout: 5000 }).then(() => true, () => false);
    if (!running && name === "firefox" && !(await firefoxHasSound(playwright()))) {
      // No device to start: what each marked word would play is still checked, sample by sample.
      for (let w = 0; w < 4; w++) {
        await page.click(`#words span >> nth=${w}`);
        await page.waitForFunction((n) => window.__sound.buffers.length === n, w + 1, { timeout: 3000 });
      }
      const res = await exactSpans(page, MARKS.slice(0, 4).map((m) => [m.startMs / 1000, (m.endMs - m.startMs) / 1000]));
      res.forEach((r, w) => checkSpan(r, `word ${w + 1}`, 1));
      return t.skip("firefox has no sound device here (no sound server): only the played buffers were checked");
    }
    assert.ok(running, `the audio context runs after a click: ${await page.textContent("#sound")}`);

    const plays = []; // [what, offset s, duration s, cut short on purpose, rate]
    const played = async (what, a, b, wait, rate = 1) => {
      const heard = 250 + (b - a) / rate; // the silent lead-in, then the span
      plays.push([what, a / 1000, (b - a) / 1000, wait !== undefined && wait < heard, rate]);
      await page.waitForFunction((n) => window.__sound.starts.length === n, plays.length, { timeout: 3000 });
      await page.waitForTimeout(wait ?? heard + 150);
    };
    const press = async (key, what, a, b, wait) => { await page.keyboard.press(key); await played(what, a, b, wait); };
    const around = (a, b) => [Math.max(0, a - 150), Math.min(CLIP_MS, b + 150)]; // "context" (C) on
    assert.equal(await page.isChecked("#context"), false, "context is off when the page loads");
    for (let w = 0; w < 4; w++) {
      const { startMs: a, endMs: b } = MARKS[w];
      await page.click(`#words span >> nth=${w}`); // clicking a marked word plays exactly it
      await played(`word ${w + 1} clicked`, a, b);
      const half = Math.floor(REPS / 2);
      for (let i = 0; i < REPS; i++) {
        if (i === half) await page.keyboard.press("c"); // the second half in context
        const [x, y] = i < half ? [a, b] : around(a, b);
        await press(" ", `word ${w + 1} (${b - a} ms) #${i + 1}${i < half ? "" : " in context"}`, x, y, i % 5 === 4 ? 15 : undefined); // every fifth: replayed at once
      }
      await page.keyboard.press("c");
    }
    // At 0.5×: the same samples, at half rate.
    await page.click("#slow");
    for (let i = 0; i < 3; i++) { await page.keyboard.press(" "); await played(`word 4 at 0.5× #${i + 1}`, 2000, 2400, 1500, 0.5); }
    await page.click("#slow");
    await page.waitForTimeout(500);
    const [va, vb] = await viewOf(page);
    for (let i = 0; i < REPS; i++) await press("v", `view #${i + 1}`, va, vb, i === REPS - 1 ? 400 : 120);
    for (let i = 0; i < REPS; i++) await press("p", `clip #${i + 1}`, 0, CLIP_MS, i === REPS - 1 ? 400 : 120);
    for (let i = 0; i < REPS; i++) await press("g", `gap #${i + 1}`, 1650, 2000, 750); // word 4 is current: after word 3, before it
    await page.keyboard.press("Escape");
    await page.waitForTimeout(100);

    const got = await starts();
    assert.equal(got.length, plays.length, "one source per play");
    got.forEach((g, i) => {
      const [what, offset, duration, cut, rate] = plays[i];
      assert.equal(g.rate, rate, `${what}: at ${rate}×`);
      assert.equal(g.state, "running", `${what}: started on a running context`);
      assert.equal(g.leadRms, 0, `${what}: the lead-in is silence`);
      assert.ok(Math.abs(g.z / g.sr - 0.25 * rate) < 1 / g.sr, `${what}: 250 ms of it, heard`);
      assert.ok(Math.abs((g.len - g.z) / g.sr - duration) < 2 / g.sr, `${what}: then ${duration} s, not ${(g.len - g.z) / g.sr}`);
      assert.ok(!g.overlap, `${what}: the play before it was stopped first`);
      if (!cut) assert.ok(g.peak > 0.05, `${what}: reaches the output (peak ${g.peak.toFixed(3)})`);
    });
    assert.match(await page.textContent("#sound"), /^sound: ready.*audio running/);
    // Each play's samples after the lead-in are exactly the clip's over its span, decoded as the page does.
    const res = await exactSpans(page, plays.map(([, a, d]) => [a, d]));
    res.forEach((r, i) => checkSpan(r, plays[i][0], plays[i][4]));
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

    // The bar under the picture: its thumb is the view; dragging it to the end shows the clip's
    // end, to the start its start; a click on the track moves the view there.
    const track = await page.locator("#scroller").boundingBox();
    let thumb = await page.locator("#thumb").boundingBox();
    assert.ok(track.height >= 10 && thumb.width >= 8 && thumb.width < track.width, `a visible thumb in a track (${JSON.stringify({ track, thumb })})`);
    const drag = async (x0, x1) => { await page.mouse.move(x0, thumb.y + thumb.height / 2); await page.mouse.down(); await page.mouse.move(x1, thumb.y + thumb.height / 2, { steps: 8 }); await page.mouse.up(); await page.waitForTimeout(50); };
    await page.evaluate(() => { window.__ev = []; for (const e of ["pointerdown", "pointermove", "pointerup", "click", "gotpointercapture", "lostpointercapture"]) document.addEventListener(e, (ev) => window.__ev.push(`${ev.type}:${ev.target.id || ev.target.tagName}:${Math.round(ev.clientX)}:${document.getElementById("view").dataset.ms}`), true); });
    const before = await viewOf(page);
    await drag(thumb.x + thumb.width / 2, track.x + track.width + 50);
    const [a2, b2] = await viewOf(page);
    assert.ok(Math.abs(b2 - CLIP_MS) <= 5, `the thumb dragged to the end shows the clip's end (${before.join("-")} → ${a2}-${b2}; thumb ${JSON.stringify(thumb)}; ${await page.evaluate(() => window.__ev.join(" "))})`);
    thumb = await page.locator("#thumb").boundingBox();
    assert.ok(Math.abs(thumb.x + thumb.width - (track.x + track.width)) <= 3, "and the thumb follows the view");
    await drag(thumb.x + thumb.width / 2, track.x - 50);
    assert.equal((await viewOf(page))[0], 0, "dragged to the start");
    await page.click("#zoomout"); await page.click("#zoomout");
    const [a3, b3] = await viewOf(page);
    assert.ok(a3 === 0 && Math.abs(b3 - CLIP_MS) <= 5, `zoomed out to the whole clip (${a3}-${b3})`);
    m = await moved(() => wheel({ deltaY: -200, ctrlKey: true, clientX: 0, clientY: 0 }));
    assert.ok(m.span < m.was * 0.8, `ctrl+wheel zooms in (${m.was} → ${m.span} ms)`);
    for (let i = 0; i < 3; i++) await page.click("#zoomin");

    // After scrolling and zooming, a click lands on the word drawn under it: bring word 3 into view
    // with the scrollbar, click inside it, and it becomes the current word.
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
    // A second click inside the current word plays it again and keeps its marks; only a drag marks.
    const n0 = await page.evaluate(() => window.__sound.buffers.length);
    await page.mouse.click(box.x + ((1575 - a) / (b - a)) * box.width, box.y + 70);
    assert.equal(await page.getAttribute("#words span >> nth=2", "title"), "1500–1650 ms", "a click on the current word leaves its marks");
    assert.equal(await page.evaluate(() => window.__sound.buffers.length), n0 + 1, "and plays it");
    // So does a click on its very edge (a short word is mostly edge); only a drag moves the edge.
    await page.mouse.click(box.x + ((1501 - a) / (b - a)) * box.width, box.y + 70);
    assert.equal(await page.getAttribute("#words span >> nth=2", "title"), "1500–1650 ms", "a click on its edge leaves its marks");
    assert.equal(await page.evaluate(() => window.__sound.buffers.length), n0 + 2, "and plays it");
    // A drag on an unmarked stretch marks the current word: word 5, after word 4.
    for (let i = 0; i < 4; i++) await page.click("#zoomout");
    await page.click("#words span >> nth=4");
    const [za, zb] = await viewOf(page);
    const xAt = (ms) => box.x + ((ms - za) / (zb - za)) * box.width;
    await page.mouse.move(xAt(2600), box.y + 70); await page.mouse.down(); await page.mouse.move(xAt(2800), box.y + 70, { steps: 6 }); await page.mouse.up();
    const [s5, e5] = (await page.getAttribute("#words span >> nth=4", "title")).match(/\d+/g).map(Number);
    assert.ok(Math.abs(s5 - 2600) <= 15 && Math.abs(e5 - 2800) <= 15, `a drag marks the word where it went (${s5}–${e5})`);
    // Context and 0.5× are off again after a reload, even where the browser restores boxes.
    await page.keyboard.press("c"); await page.click("#slow");
    assert.ok((await page.isChecked("#context")) && (await page.isChecked("#slow")));
    await page.reload();
    await page.waitForFunction(() => document.getElementById("clipname").textContent === "c1");
    assert.equal(await page.isChecked("#context"), false, "context is off after a reload");
    assert.equal(await page.isChecked("#slow"), false, "0.5× is off after a reload");
  });

  test(`prefills_from_a_seed_${name}`, async (t) => {
    const words = "one two three four five six".split(" ");
    const seed = { clip: "c1", source: "mfa-3.4.4/english_mfa-v3.1.0", words: words.map((text, k) => (k === 5 ? { text } : { text, startMs: 500 + k * 500, endMs: 800 + k * 500 })) };
    const page = await open(t, name, launch, {}, { marks: null, seed });
    if (!page) return;
    assert.ok(await page.isVisible("#prefill"), "the marks are shown as pre-filled");
    assert.match(await page.textContent("#prefill"), /pre-filled from mfa-3\.4\.4\/english_mfa/);
    assert.equal(await page.getAttribute("#words span >> nth=1", "title"), "1000–1300 ms", "the seed's marks are the starting marks");
    assert.equal(await page.getAttribute("#words span >> nth=5", "title"), "not marked", "a word MFA did not align starts unmarked");
    assert.match(await page.getAttribute("#words span >> nth=5", "class"), /\bcur\b/, "and is the current word");
    // An edit is a draft that remembers its seed; after a reload the draft wins over the seed.
    await page.keyboard.press("]");
    const edited = await page.getAttribute("#words span >> nth=5", "title");
    await page.click("#words span >> nth=0");
    await page.keyboard.press("]");
    assert.equal(await page.getAttribute("#words span >> nth=0", "title"), "505–800 ms");
    assert.equal(await page.evaluate(() => localStorage.getItem("speech-label:en:c1:seed")), JSON.stringify("mfa-3.4.4/english_mfa-v3.1.0"));
    await page.reload();
    await page.waitForFunction(() => document.getElementById("clipname").textContent === "c1");
    assert.equal(await page.getAttribute("#words span >> nth=0", "title"), "505–800 ms", "the draft, not the seed");
    assert.ok(await page.isVisible("#prefill"), "still shown as started from the seed");
    assert.equal(edited, "not marked");
    // Saved (word 6 skipped): the label names the seed, and the clip reopens as the owner's.
    const savedSeed = async () => page.evaluate(async () => (await (await fetch("/api/clip/c1", { headers: { "x-label-token": document.querySelector('meta[name="label-token"]').content } })).json()).savedSeed);
    await page.click("#words span >> nth=5");
    await page.keyboard.press("s");
    await page.keyboard.press("Control+s");
    await page.waitForFunction(() => /^saved/.test(document.getElementById("msg").textContent));
    assert.equal(await savedSeed(), "mfa-3.4.4/english_mfa-v3.1.0");
    assert.equal(await page.evaluate(() => localStorage.getItem("speech-label:en:c1:seed")), null, "the save drops the draft's seed");
  });

  test(`a_draft_from_before_the_seed_wins_${name}`, async (t) => {
    const words = "one two three four five six".split(" ");
    const seed = { clip: "c1", source: "mfa-3.4.4/english_mfa-v3.1.0", words: words.map((text, k) => ({ text, startMs: 500 + k * 500, endMs: 800 + k * 500 })) };
    const own = words.map((_, k) => ({ startMs: 400 + k * 500, endMs: 700 + k * 500 }));
    const page = await open(t, name, launch, {}, { marks: own, seed });
    if (!page) return;
    assert.equal(await page.isVisible("#prefill"), false, "not shown as pre-filled");
    assert.equal(await page.getAttribute("#words span >> nth=1", "title"), "900–1200 ms", "the owner's draft, not the seed");
    await page.keyboard.press("Control+s");
    await page.waitForFunction(() => /^saved/.test(document.getElementById("msg").textContent));
    const c = await page.evaluate(async () => (await (await fetch("/api/clip/c1", { headers: { "x-label-token": document.querySelector('meta[name="label-token"]').content } })).json()));
    assert.equal(c.savedSeed, null, "and its label says it started from no seed");
  });

}
