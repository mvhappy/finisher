// The labelling page (8C Task 23a). It knows only the reference words of a clip and the audio;
// the times are the labeller's own. Start = first audible energy of the word's first phone,
// end = last audible energy of its last phone (testdata/speech-gate/LABELLING.md).
"use strict";
(() => {
  const TOKEN = document.querySelector('meta[name="label-token"]').content;
  const NUDGE = 5;
  const GRAB = 6; // px around an edge that picks it up
  const $ = (id) => document.getElementById(id);
  // The language this page labels: `?lang=` in the link, else the last one chosen here, else the
  // server's first. Every call names it; the server refuses a clip of another language.
  let lang = new URLSearchParams(location.search).get("lang") || (() => { try { return localStorage.getItem("speech-label:lang"); } catch { return null; } })() || "";
  const withLang = (path) => (lang ? `${path}${path.includes("?") ? "&" : "?"}lang=${encodeURIComponent(lang)}` : path);
  const api = async (path, opts = {}) => {
    const r = await fetch(withLang(path), { ...opts, headers: { "x-label-token": TOKEN, ...(opts.headers || {}) } });
    const type = r.headers.get("content-type") || "";
    const body = type.startsWith("application/json") ? await r.json() : await r.arrayBuffer();
    return { ok: r.ok, status: r.status, body };
  };
  const store = {
    get(k) { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } },
    set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
    drop(k) { try { localStorage.removeItem(k); } catch {} },
  };

  const { wav, spaceSpan, soundText } = globalThis.SpeechLabelPlay;
  const player = $("player"); // every span is played through this one <audio> element (play.js)
  let url; // the blob URL of the span it holds
  let sound = { loaded: false }; // what the sound line shows
  let list = { clips: [], next: [] };
  let clip; // { id, words: [text], marks: [{startMs, endMs} | {skip, reason} | {}], buffer, peaks, spec }
  let cur = 0;
  let view = { a: 0, b: 1000 };
  let undo = [];
  let playing;
  let drag;

  const msg = (text, err = false) => { $("msg").textContent = text; $("msg").className = err ? "err" : ""; };
  const setSound = (s) => { sound = s; $("sound").textContent = soundText(s); $("sound").className = s.error ? "err" : ""; };
  const soundOf = () => ({ loaded: true, playing: !!playing, durMs: durMs() });
  const why = (e) => `${e?.name || "Error"}${e?.message ? `: ${e.message}` : ""}`;
  const durMs = () => (clip ? Math.floor((clip.buffer.length / clip.buffer.sampleRate) * 1000) : 0);
  // A draft is kept per language and clip, never by token or port, so it outlives a restart.
  const draftKey = (id) => `speech-label:${lang}:${id}`;
  const snapshot = () => { undo.push(JSON.stringify(clip.marks)); if (undo.length > 200) undo.shift(); };
  const changed = () => { store.set(draftKey(clip.id), clip.marks); draw(); words(); };

  async function loadList(pick) {
    const at = lang;
    let r = await api("/api/clips");
    if (lang !== at) return; // the language was switched meanwhile: that switch lists its own
    if (r.status === 404 && lang) { lang = ""; r = await api("/api/clips"); } // a language no longer served
    if (lang !== at && at !== "") return;
    if (!r.ok) throw new Error(`could not list the clips (${r.status})`);
    list = r.body;
    lang = list.lang;
    try { localStorage.setItem("speech-label:lang", lang); } catch {}
    $("lang").textContent = `Speech labels: ${list.lang}`;
    const sel = $("langsel");
    sel.textContent = "";
    for (const l of list.langs || [list.lang]) {
      const o = document.createElement("option");
      o.value = l; o.textContent = l; o.selected = l === lang;
      sel.appendChild(o);
    }
    sel.hidden = (list.langs || []).length < 2;
    const p = list.progress;
    $("progress").textContent = `${p.labelled} of ${p.total} words labelled` + (list.measurable ? "" : " — not measurable (see LABELLING.md)");
    const box = $("clips");
    box.textContent = "";
    for (const c of list.clips) {
      const b = document.createElement("button");
      b.textContent = `${c.id} (${c.words})`;
      b.className = `${c.state}${list.next.includes(c.id) ? " next" : ""}${clip && clip.id === c.id ? " on" : ""}`;
      b.title = list.next.includes(c.id) ? "label this clip next" : c.state;
      if (c.state !== "excluded") b.onclick = () => open(c.id).catch((e) => msg(String(e), true));
      box.appendChild(b);
    }
    if (pick) {
      const first = list.next[0] || (list.clips.find((c) => c.state === "todo") || list.clips.find((c) => c.state !== "excluded") || {}).id;
      if (first) await open(first);
    }
  }

  async function open(id) {
    stop();
    msg("loading …");
    const at = lang;
    const [c, a] = await Promise.all([api(`/api/clip/${id}`), api(`/api/audio/${id}`)]);
    if (lang !== at) return; // the language was switched meanwhile
    if (!c.ok || !a.ok) return msg(`could not load ${id}`, true);
    // Decoding needs no gesture and no running context: an offline one only decodes.
    let buffer;
    try {
      buffer = await new OfflineAudioContext(1, 1, 48000).decodeAudioData(a.body);
    } catch (e) {
      if (lang !== at) return;
      blank();
      loadList(false).catch(() => {});
      setSound({ error: `could not decode the audio of ${id} (${why(e)})` });
      return msg(`could not decode the audio of ${id}: ${why(e)}`, true);
    }
    if (lang !== at) return;
    const draft = store.get(draftKey(id));
    const fromSaved = (c.body.saved || []).map((w) => (w.skip ? { skip: true, reason: w.reason } : { startMs: w.startMs, endMs: w.endMs }));
    const marks = Array.isArray(draft) && draft.length === c.body.words.length ? draft : fromSaved.length ? fromSaved : c.body.words.map(() => ({}));
    stop(); // a span of the previous clip played while this one loaded
    clip = { id, words: c.body.words, marks, buffer, mono: mono(buffer) };
    analyse();
    undo = [];
    cur = Math.max(0, marks.findIndex((m) => !m.skip && m.startMs === undefined));
    view = { a: 0, b: Math.min(durMs(), 4000) };
    $("clipname").textContent = id;
    loadList(false);
    focusWord();
    setSound(soundOf());
    msg(draft ? "an unsaved draft was restored" : "");
  }

  /** The clip's channels, averaged (a stereo file is heard and drawn whole). */
  function mono(buffer) {
    if (buffer.numberOfChannels === 1) return buffer.getChannelData(0);
    const out = new Float32Array(buffer.length);
    for (let c = 0; c < buffer.numberOfChannels; c++) { const d = buffer.getChannelData(c); for (let i = 0; i < d.length; i++) out[i] += d[i] / buffer.numberOfChannels; }
    return out;
  }

  /** No clip shown (a language switch, or a clip whose audio does not decode). */
  function blank() {
    stop();
    clip = undefined;
    $("clipname").textContent = "";
    $("words").textContent = "";
    for (const c of [$("wave"), $("spec")]) c.getContext("2d").clearRect(0, 0, c.width, c.height);
  }

  // Waveform peaks (one min/max pair per ms) and a log-magnitude spectrogram (25 ms Hann
  // window, 5 ms hop), computed once per clip.
  function analyse() {
    const data = clip.mono;
    const sr = clip.buffer.sampleRate;
    const perMs = sr / 1000;
    const n = Math.ceil(data.length / perMs);
    const peaks = new Float32Array(n * 2);
    for (let i = 0; i < n; i++) {
      let lo = 0, hi = 0;
      for (let j = Math.floor(i * perMs); j < Math.min(data.length, Math.floor((i + 1) * perMs)); j++) { lo = Math.min(lo, data[j]); hi = Math.max(hi, data[j]); }
      peaks[2 * i] = lo; peaks[2 * i + 1] = hi;
    }
    let size = 1; while (size < 0.025 * sr) size <<= 1;
    const hop = Math.max(1, Math.round(0.005 * sr));
    const frames = Math.max(1, Math.floor((data.length - size) / hop) + 1);
    const bins = Math.min(size / 2, Math.round((8000 / sr) * size)); // up to 8 kHz
    const spec = new Float32Array(frames * bins);
    const win = Float32Array.from({ length: size }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (size - 1)));
    const re = new Float32Array(size), im = new Float32Array(size);
    let max = -Infinity;
    for (let f = 0; f < frames; f++) {
      for (let i = 0; i < size; i++) { re[i] = (data[f * hop + i] || 0) * win[i]; im[i] = 0; }
      fft(re, im);
      for (let k = 0; k < bins; k++) { const v = 10 * Math.log10(re[k] * re[k] + im[k] * im[k] + 1e-12); spec[f * bins + k] = v; if (v > max) max = v; }
    }
    clip.peaks = peaks;
    clip.spec = { data: spec, frames, bins, hopMs: (hop / sr) * 1000, max };
  }

  function fft(re, im) {
    const n = re.length;
    for (let i = 1, j = 0; i < n; i++) {
      let bit = n >> 1;
      for (; j & bit; bit >>= 1) j ^= bit;
      j ^= bit;
      if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; }
    }
    for (let len = 2; len <= n; len <<= 1) {
      const ang = (-2 * Math.PI) / len, wr = Math.cos(ang), wi = Math.sin(ang);
      for (let i = 0; i < n; i += len) {
        let cr = 1, ci = 0;
        for (let j = 0; j < len / 2; j++) {
          const a = i + j, b = a + len / 2;
          const tr = re[b] * cr - im[b] * ci, ti = re[b] * ci + im[b] * cr;
          re[b] = re[a] - tr; im[b] = im[a] - ti; re[a] += tr; im[a] += ti;
          const nr = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = nr;
        }
      }
    }
  }

  const css = (v) => getComputedStyle(document.documentElement).getPropertyValue(v).trim();
  const xOf = (ms, w) => ((ms - view.a) / (view.b - view.a)) * w;
  const msOf = (x, w) => Math.round(view.a + (x / w) * (view.b - view.a));

  function draw() {
    if (!clip) return;
    for (const c of [$("wave"), $("spec")]) c.width = c.clientWidth * devicePixelRatio;
    const wave = $("wave"), g = wave.getContext("2d"), W = wave.width, H = wave.height;
    g.clearRect(0, 0, W, H);
    g.fillStyle = css("--wave");
    for (let x = 0; x < W; x++) {
      const a = Math.floor(msOf(x, W)), b = Math.max(a + 1, Math.floor(msOf(x + 1, W)));
      let lo = 0, hi = 0;
      for (let i = Math.max(0, a); i < Math.min(b, clip.peaks.length / 2); i++) { lo = Math.min(lo, clip.peaks[2 * i]); hi = Math.max(hi, clip.peaks[2 * i + 1]); }
      g.fillRect(x, H / 2 - hi * (H / 2), 1, Math.max(1, (hi - lo) * (H / 2)));
    }
    const spec = $("spec"), s = spec.getContext("2d"), SW = spec.width, SH = spec.height;
    const img = s.createImageData(SW, SH), { data, frames, bins, hopMs, max } = clip.spec;
    for (let x = 0; x < SW; x++) {
      const f = Math.min(frames - 1, Math.max(0, Math.floor(msOf(x, SW) / hopMs)));
      for (let y = 0; y < SH; y++) {
        const k = Math.floor(((SH - 1 - y) / SH) * bins);
        const v = Math.max(0, Math.min(255, 255 + ((data[f * bins + k] - max) * 255) / 70));
        const p = (y * SW + x) * 4;
        img.data[p] = img.data[p + 1] = img.data[p + 2] = 255 - v; img.data[p + 3] = 255;
      }
    }
    s.putImageData(img, 0, 0);
    for (const [c, ctx2] of [[wave, g], [spec, s]]) {
      ctx2.font = `${12 * devicePixelRatio}px system-ui`;
      clip.marks.forEach((m, i) => {
        if (m.startMs === undefined) return;
        const x0 = xOf(m.startMs, c.width), x1 = xOf(m.endMs, c.width);
        if (x1 < 0 || x0 > c.width) return;
        ctx2.fillStyle = i === cur ? "rgba(232,89,12,0.18)" : "rgba(10,102,216,0.12)";
        ctx2.fillRect(x0, 0, x1 - x0, c.height);
        ctx2.fillStyle = i === cur ? css("--cur") : css("--accent");
        ctx2.fillRect(x0 - 1, 0, 2, c.height); ctx2.fillRect(x1 - 1, 0, 2, c.height);
        if (c === wave) ctx2.fillText(clip.words[i], x0 + 3, 14 * devicePixelRatio);
      });
      if (playing && playing.at !== undefined) { ctx2.fillStyle = css("--skip"); ctx2.fillRect(xOf(playing.at, c.width), 0, 1, c.height); }
    }
  }

  function words() {
    const box = $("words");
    box.textContent = "";
    clip.words.forEach((w, i) => {
      const m = clip.marks[i], sp = document.createElement("span");
      sp.textContent = w;
      sp.className = `${m.skip ? "skip" : m.startMs !== undefined ? "done" : ""}${i === cur ? " cur" : ""}`;
      sp.title = m.skip ? `skipped: ${m.reason}` : m.startMs !== undefined ? `${m.startMs}–${m.endMs} ms` : "not marked";
      sp.onclick = () => { cur = i; focusWord(); };
      box.appendChild(sp);
    });
    const done = clip.marks.filter((m) => m.skip || m.startMs !== undefined).length;
    $("save").title = `save the clip (Ctrl+S): ${done} of ${clip.words.length} words done`;
  }

  /** The bounds a word's edges may move in: after the previous marked word, before the next. */
  function room(i) {
    let lo = 0, hi = durMs();
    for (let j = i - 1; j >= 0; j--) if (clip.marks[j].endMs !== undefined) { lo = clip.marks[j].endMs; break; }
    for (let j = i + 1; j < clip.marks.length; j++) if (clip.marks[j].startMs !== undefined) { hi = clip.marks[j].startMs; break; }
    return [lo, hi];
  }

  function focusWord() {
    const m = clip.marks[cur];
    if (m.startMs !== undefined && (m.startMs < view.a || m.endMs > view.b)) {
      const w = view.b - view.a, mid = (m.startMs + m.endMs) / 2;
      view = clamp(mid - w / 2, mid + w / 2);
    } else if (m.startMs === undefined) {
      const [lo] = room(cur);
      if (lo < view.a || lo > view.b) { const w = view.b - view.a; view = clamp(lo - w * 0.1, lo + w * 0.9); }
    }
    draw(); words();
  }

  function clamp(a, b) {
    const w = Math.max(50, Math.min(durMs(), b - a));
    a = Math.max(0, Math.min(durMs() - w, a));
    return { a, b: a + w };
  }

  // Called from inside the click or key handler, so the browser counts play() as the user's.
  function play(a, b) {
    stop();
    if (!clip || !(b > a)) return;
    const rate = $("slow").checked ? 0.5 : 1;
    const old = url;
    url = URL.createObjectURL(new Blob([wav(clip.mono, clip.buffer.sampleRate, a, b)], { type: "audio/wav" }));
    for (const k of ["preservesPitch", "webkitPreservesPitch", "mozPreservesPitch"]) if (k in player) player[k] = false; // 0.5× as before: slower and lower
    player.defaultPlaybackRate = rate;
    player.src = url;
    player.playbackRate = rate;
    if (old) URL.revokeObjectURL(old);
    const me = (playing = { a, b });
    setSound(soundOf());
    player.play().catch((e) => {
      if (playing !== me) return; // stopped or replaced meanwhile
      playing = undefined;
      draw();
      setSound({ error: `the browser did not play the clip (${why(e)})` });
    });
    const tick = () => {
      if (playing !== me) return;
      me.at = a + player.currentTime * 1000;
      draw();
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }
  function stop() {
    if (!playing) return;
    playing = undefined;
    player.pause();
    draw();
    if (clip) setSound(soundOf());
  }
  // Ended, or paused by something else (a media key, the system's Now Playing control, a call);
  // not a pause that a new play() has already undone.
  for (const ev of ["ended", "pause"]) player.addEventListener(ev, () => { if (playing && player.paused) { playing = undefined; draw(); if (clip) setSound(soundOf()); } });
  player.addEventListener("error", () => {
    if (!playing) return;
    playing = undefined;
    draw();
    const e = player.error;
    setSound({ error: `the browser could not play the clip (media error ${e ? e.code : "?"}${e && e.message ? `: ${e.message}` : ""})` });
  });

  // Space: a marked word itself; an unmarked one from where it can start.
  function playWord() { play(...spaceSpan(clip.marks[cur], room(cur))); }
  function playGap() {
    const m = clip.marks[cur], [lo, hi] = room(cur);
    if (m.startMs !== undefined) play(lo, m.startMs); else play(lo, Math.min(hi, lo + 1000));
  }

  function nudge(edge, d) {
    const m = clip.marks[cur];
    if (m.startMs === undefined) return;
    const [lo, hi] = room(cur);
    snapshot();
    if (edge === "start") m.startMs = Math.max(lo, Math.min(m.endMs - 1, m.startMs + d));
    else m.endMs = Math.min(hi, Math.max(m.startMs + 1, m.endMs + d));
    changed();
  }

  function zoom(f, at) {
    const w = (view.b - view.a) * f, c = at ?? (view.a + view.b) / 2, r = (c - view.a) / (view.b - view.a);
    view = clamp(c - w * r, c - w * r + w);
    draw();
  }

  function pointer(e) {
    const c = e.currentTarget, r = c.getBoundingClientRect();
    return { x: (e.clientX - r.left) * devicePixelRatio, w: c.width };
  }
  // Only the current word's edges can be dragged; a press inside another marked word makes it
  // current; anywhere else, a drag marks the current word afresh.
  function down(e) {
    if (!clip) return;
    const { x, w } = pointer(e);
    const m = clip.marks[cur];
    if (m.startMs !== undefined) {
      for (const edge of ["startMs", "endMs"]) {
        if (Math.abs(xOf(m[edge], w) - x) <= GRAB * devicePixelRatio) { snapshot(); drag = { edge, i: cur }; return; }
      }
    }
    const at0 = msOf(x, w);
    const hit = clip.marks.findIndex((k, i) => i !== cur && k.startMs !== undefined && at0 >= k.startMs && at0 <= k.endMs);
    if (hit !== -1) { cur = hit; focusWord(); return; }
    const [lo, hi] = room(cur);
    const at = Math.max(lo, Math.min(hi, at0));
    snapshot();
    clip.marks[cur] = { startMs: at, endMs: Math.min(hi, at + 1) };
    drag = { edge: "endMs", i: cur, from: at };
    changed();
  }
  function move(e) {
    if (!drag) return;
    const { x, w } = pointer(e), m = clip.marks[drag.i], [lo, hi] = room(drag.i);
    let at = Math.max(lo, Math.min(hi, msOf(x, w)));
    if (drag.from !== undefined) { m.startMs = Math.min(drag.from, at); m.endMs = Math.max(drag.from + 1, at, m.startMs + 1); m.endMs = Math.min(m.endMs, hi); }
    else if (drag.edge === "startMs") m.startMs = Math.min(at, m.endMs - 1);
    else m.endMs = Math.max(at, m.startMs + 1);
    draw();
  }
  function up() {
    if (!drag) return;
    const m = clip.marks[drag.i];
    drag = undefined;
    if (m.endMs - m.startMs < 10) msg("a very short word: drag across the whole word, or nudge its end");
    changed();
  }

  async function save() {
    const open = clip.marks.findIndex((m) => !m.skip && m.startMs === undefined);
    if (open !== -1) { cur = open; focusWord(); return msg(`word ${open + 1} (“${clip.words[open]}”) is neither marked nor skipped`, true); }
    const body = { words: clip.marks.map((m, i) => (m.skip ? { text: clip.words[i], skip: true, reason: m.reason } : { text: clip.words[i], startMs: m.startMs, endMs: m.endMs })) };
    const r = await api(`/api/label/${clip.id}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) });
    if (!r.ok) return msg(`not saved: ${(r.body.errors || [r.body.error]).join("; ")}`, true);
    store.drop(draftKey(clip.id));
    msg(r.body.next.length ? `saved; label ${r.body.next[0]} next (a clip was excluded)` : "saved");
    await loadList(false);
  }

  const on = (id, f) => { $(id).onclick = () => { if (clip) f(); }; };
  on("prev", () => { cur = Math.max(0, cur - 1); focusWord(); });
  on("next", () => { cur = Math.min(clip.words.length - 1, cur + 1); focusWord(); });
  on("playclip", () => play(0, durMs())); on("playword", playWord); on("playgap", playGap); on("playview", () => play(view.a, view.b)); on("stop", stop);
  on("zoomin", () => zoom(0.5)); on("zoomout", () => zoom(2));
  on("fit", () => { const m = clip.marks[cur]; if (m.startMs !== undefined) { const pad = Math.max(100, (m.endMs - m.startMs) * 0.5); view = clamp(m.startMs - pad, m.endMs + pad); draw(); } });
  on("skip", () => { snapshot(); clip.marks[cur] = { skip: true, reason: $("reason").value }; changed(); cur = Math.min(clip.words.length - 1, cur + 1); focusWord(); });
  on("clear", () => { snapshot(); clip.marks[cur] = {}; changed(); });
  on("undo", () => { if (undo.length) { clip.marks = JSON.parse(undo.pop()); changed(); } });
  on("save", save);
  // A select keeps the focus after a choice and would take Space and the letter keys: give it back.
  $("reason").addEventListener("change", (e) => e.target.blur());
  $("langsel").onchange = async (e) => {
    e.target.blur();
    lang = e.target.value;
    blank();
    setSound({ loaded: false });
    msg("");
    await loadList(true).catch((err) => msg(String(err), true));
  };
  for (const c of [$("wave"), $("spec")]) {
    c.addEventListener("pointerdown", (e) => { c.setPointerCapture(e.pointerId); down(e); });
    c.addEventListener("pointermove", move);
    c.addEventListener("pointerup", up);
    c.addEventListener("wheel", (e) => {
      e.preventDefault();
      const { x, w } = pointer(e);
      if (e.ctrlKey || e.metaKey) zoom(e.deltaY > 0 ? 1.25 : 0.8, msOf(x, w));
      else { const d = ((e.deltaY || e.deltaX) / 500) * (view.b - view.a); view = clamp(view.a + d, view.b + d); draw(); }
    }, { passive: false });
  }
  addEventListener("keydown", (e) => {
    if (!clip || e.target.tagName === "SELECT") return;
    const k = e.key;
    if ((e.ctrlKey || e.metaKey) && k === "z") { e.preventDefault(); $("undo").click(); }
    else if ((e.ctrlKey || e.metaKey) && k === "s") { e.preventDefault(); save(); }
    else if (e.ctrlKey || e.metaKey || e.altKey) return; // the browser's own (print, find, paste …)
    else if (k === " ") { e.preventDefault(); if (e.target.blur && e.target !== document.body) e.target.blur(); playWord(); } // a focused button or box would take the key too
    else if (k === "p" || k === "P") $("playclip").click();
    else if (k === "ArrowLeft") $("prev").click();
    else if (k === "ArrowRight") $("next").click();
    else if (k === "[") nudge("start", -NUDGE);
    else if (k === "]") nudge("start", NUDGE);
    else if (k === "{") nudge("end", -NUDGE);
    else if (k === "}") nudge("end", NUDGE);
    else if (k === "g" || k === "G") playGap();
    else if (k === "v" || k === "V") play(view.a, view.b);
    else if (k === "f" || k === "F") $("fit").click();
    else if (k === "s" || k === "S") $("skip").click();
    else if (k === "+" || k === "=") zoom(0.5);
    else if (k === "-") zoom(2);
    else if (k === "Escape") stop();
    else if (k === "Backspace") $("clear").click();
  });
  addEventListener("resize", draw);
  loadList(true).catch((e) => msg(String(e), true));
})();
