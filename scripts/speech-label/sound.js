// The labelling page's player (#847). Every span is played through one Web Audio context that is
// made and resumed inside the first click or key press and then never stops: a near-silent source
// keeps it, and the sound device behind it, awake, so a 100 ms word is not lost while a sleeping
// output (Bluetooth headphones above all) wakes up, as it was when each span opened its own
// <audio> stream. On an iPhone or iPad the page asks to play as media (navigator.audioSession), so
// the silent switch does not mute it; one without that (before iOS 16.4) plays each span through
// an <audio> element instead, which the switch does not mute, after 250 ms of silence that lets
// its output wake.
"use strict";
(() => {
  const { wav } = globalThis.SpeechLabelPlay;
  const LEAD = 0.03; // s between a press and the sound: time for the graph to take the source
  const RAMP = 0.003; // s of fade at each end, so a cut makes no click
  const KEEP = 3e-5; // the keep-awake level, about -90 dBFS: not digital silence, never heard
  const session = navigator.audioSession;
  if (session) try { session.type = "playback"; } catch {}
  const ios = /iP(hone|ad|od)/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
  const element = (ios && !session) || new URLSearchParams(location.search).get("player") === "element";

  /** A player for the page. `onChange()` runs when a play ends or the output's state changes. */
  function create(onChange) {
    let ctx; // the one context, once a gesture made it
    let cur; // the play in progress: { a, b, rate, stop(), at() }
    const AC = window.AudioContext || window.webkitAudioContext;

    /** Makes or resumes the context; called inside a gesture. */
    function wake() {
      if (element) return;
      if (!ctx) {
        ctx = new AC();
        ctx.onstatechange = onChange;
        const keep = ctx.createConstantSource ? ctx.createConstantSource() : undefined;
        if (keep) { keep.offset.value = KEEP; keep.connect(ctx.destination); keep.start(); }
        onChange();
      }
      if (ctx.state !== "running") ctx.resume().catch(() => {});
    }

    function stop() {
      if (!cur) return;
      const c = cur;
      cur = undefined;
      c.stop();
    }

    /** Plays `a`–`b` ms of `buffer` (its mono samples in `mono`) at `rate`; `onError(text)` if it cannot. */
    function play(buffer, mono, a, b, rate, onError) {
      stop();
      wake();
      if (element) return playElement(mono, buffer.sampleRate, a, b, rate, onError);
      const dur = (b - a) / 1000;
      const g = ctx.createGain();
      g.connect(ctx.destination);
      const src = ctx.createBufferSource();
      src.buffer = buffer;
      src.playbackRate.value = rate;
      src.connect(g);
      const me = { a, b, rate, t0: undefined };
      me.stop = () => { try { src.stop(); } catch {} src.disconnect(); g.disconnect(); };
      me.at = () => (me.t0 === undefined ? a : Math.min(b, a + Math.max(0, ctx.currentTime - me.t0) * 1000 * rate));
      src.onended = () => { if (cur === me) { cur = undefined; me.stop(); onChange(); } };
      cur = me;
      const go = () => {
        if (cur !== me) return;
        const t = ctx.currentTime + LEAD, end = t + dur / rate, r = Math.min(RAMP, dur / rate / 4);
        g.gain.setValueAtTime(0, t);
        g.gain.linearRampToValueAtTime(1, t + r);
        g.gain.setValueAtTime(1, end - r);
        g.gain.linearRampToValueAtTime(0, end);
        src.start(t, a / 1000, dur);
        me.t0 = t;
      };
      if (ctx.state === "running") go();
      else ctx.resume().then(go, (e) => { if (cur === me) { cur = undefined; onError(`the browser did not start the sound (${e?.name || e})`); } });
    }

    let el, url;
    function playElement(mono, sr, a, b, rate, onError) {
      const LEAD_MS = 250;
      el = el || Object.assign(document.createElement("audio"), { preload: "auto" });
      el.setAttribute("playsinline", "");
      const old = url;
      const body = wav(mono, sr, a, b);
      const pad = new Uint8Array(Math.round((LEAD_MS / 1000) * sr) * 2);
      const out = new Uint8Array(body.length + pad.length);
      out.set(body.subarray(0, 44)); out.set(pad, 44); out.set(body.subarray(44), 44 + pad.length);
      const v = new DataView(out.buffer);
      v.setUint32(4, out.length - 8, true); v.setUint32(40, out.length - 44, true);
      url = URL.createObjectURL(new Blob([out], { type: "audio/wav" }));
      for (const k of ["preservesPitch", "webkitPreservesPitch"]) if (k in el) el[k] = false;
      el.defaultPlaybackRate = rate;
      el.src = url;
      el.playbackRate = rate;
      if (old) URL.revokeObjectURL(old);
      const me = { a, b, rate };
      me.stop = () => el.pause();
      me.at = () => Math.min(b, a + Math.max(0, el.currentTime * 1000 - LEAD_MS));
      el.onended = el.onpause = () => { if (cur === me && el.paused) { cur = undefined; onChange(); } };
      cur = me;
      el.play().catch((e) => { if (cur === me) { cur = undefined; onError(`the browser did not play the clip (${e?.name || e})`); } });
    }

    return {
      wake,
      play,
      stop,
      playing: () => !!cur,
      /** Where the play is, in ms of the clip; undefined when nothing plays. */
      at: () => (cur ? cur.at() : undefined),
      /** The output's state for the sound line. */
      audio: () => (element ? "element" : ctx ? ctx.state : "none"),
    };
  }

  globalThis.SpeechLabelSound = { create };
})();
