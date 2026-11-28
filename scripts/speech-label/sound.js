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
  const LEAD = 0.03; // s between a press and the buffer's start: time for the graph to take it
  const SILENCE_MS = 250; // generated silence before every span: a waking output loses it, not the word
  const RAMP = 0.003; // s of fade when a play is stopped or replaced, so the cut makes no click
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

    // A tab left hidden for 5 minutes lets the device sleep; it wakes when the tab is shown again.
    let idle;
    document.addEventListener("visibilitychange", () => {
      clearTimeout(idle);
      if (!ctx) return;
      if (document.hidden) idle = setTimeout(() => { if (!cur) ctx.suspend().catch(() => {}); }, 5 * 60 * 1000);
      else if (ctx.state !== "running") ctx.resume().catch(() => {});
    });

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
      // The span's own samples, exactly, after SILENCE_MS of zeros (in heard time, at any rate).
      const z = Math.round((SILENCE_MS / 1000) * rate * buffer.sampleRate);
      const i0 = Math.max(0, Math.round((a / 1000) * buffer.sampleRate)), i1 = Math.min(buffer.length, Math.round((b / 1000) * buffer.sampleRate));
      const span = ctx.createBuffer(buffer.numberOfChannels, z + Math.max(1, i1 - i0), buffer.sampleRate);
      for (let c = 0; c < buffer.numberOfChannels; c++) span.getChannelData(c).set(buffer.getChannelData(c).subarray(i0, i1), z);
      const lead = z / buffer.sampleRate / rate; // s of silence, heard
      const g = ctx.createGain();
      g.connect(ctx.destination);
      const src = ctx.createBufferSource();
      src.buffer = span;
      src.playbackRate.value = rate;
      src.connect(g);
      const me = { a, b, rate, t0: undefined };
      const done = () => { src.disconnect(); g.disconnect(); };
      // A stop fades out over RAMP too; a source not started yet just never starts.
      me.stop = () => {
        const now = ctx.currentTime;
        try {
          g.gain.cancelScheduledValues(now);
          g.gain.setValueAtTime(g.gain.value, now);
          g.gain.linearRampToValueAtTime(0, now + RAMP);
          if (me.t0 !== undefined) src.stop(now + RAMP);
        } catch {}
        setTimeout(done, 100);
      };
      // Where the sound is that is heard now: the context's time less the output's latency
      // (Bluetooth adds a fifth of a second), so the playhead does not run ahead of the ear.
      const lat = () => ctx.outputLatency || ctx.baseLatency || 0;
      me.at = () => (me.t0 === undefined ? a : Math.min(b, a + Math.max(0, ctx.currentTime - lat() - me.t0 - lead) * 1000 * rate));
      src.onended = () => { done(); if (cur === me) { cur = undefined; onChange(); } };
      cur = me;
      const go = () => {
        if (cur !== me) return;
        const t = ctx.currentTime + LEAD;
        src.start(t);
        me.t0 = t;
        if (me.slow) onError(undefined); // it did start: take the notice back
      };
      const fail = (why) => { if (cur === me && me.t0 === undefined) { cur = undefined; onError(why); } };
      if (ctx.state === "running") go();
      else {
        ctx.resume().then(go, (e) => fail(`the browser did not start the sound (${e?.name || e})`));
        // Slow to start (a waking Bluetooth output): say so, but still play once it runs.
        setTimeout(() => { if (cur === me && me.t0 === undefined) (me.slow = true), onError(`the sound is slow to start (audio ${ctx.state}): click the page or press a key if nothing plays`); }, 1500);
      }
    }

    let el, url;
    function playElement(mono, sr, a, b, rate, onError) {
      const LEAD_MS = 250;
      el = el || Object.assign(document.createElement("audio"), { preload: "auto" });
      el.setAttribute("playsinline", "");
      const old = url;
      url = URL.createObjectURL(new Blob([wav(mono, sr, a, b, LEAD_MS * rate)], { type: "audio/wav" })); // 250 ms heard
      for (const k of ["preservesPitch", "webkitPreservesPitch"]) if (k in el) el[k] = false;
      el.defaultPlaybackRate = rate;
      el.src = url;
      el.playbackRate = rate;
      if (old) URL.revokeObjectURL(old);
      const me = { a, b, rate };
      me.stop = () => el.pause();
      me.at = () => Math.min(b, a + Math.max(0, el.currentTime * 1000 - LEAD_MS * rate));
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
