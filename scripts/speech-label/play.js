// The labelling page's sound (8C Task 23a, #847), with no browser API in it so that it is tested
// under node. A span of the decoded clip is played as a 16-bit PCM WAV through an <audio> element:
// sample-exact like a Web Audio buffer source, but it needs no AudioContext to be resumed inside a
// gesture, and an iPhone or iPad plays it with the silent switch on (Web Audio is muted by it).
"use strict";
(() => {
  /** A 16-bit mono PCM WAV of `samples` (one channel, `rate` Hz) from `aMs` to `bMs`, clamped to
   * the clip, after `leadMs` of silence; an empty span gives a WAV with only the silence. */
  function wav(samples, rate, aMs, bMs, leadMs = 0) {
    const i0 = Math.max(0, Math.min(samples.length, Math.round((aMs / 1000) * rate)));
    const i1 = Math.max(i0, Math.min(samples.length, Math.round((bMs / 1000) * rate)));
    const z = Math.max(0, Math.round((leadMs / 1000) * rate));
    const n = z + i1 - i0;
    const out = new Uint8Array(44 + 2 * n);
    const v = new DataView(out.buffer);
    const tag = (at, s) => { for (let k = 0; k < 4; k++) out[at + k] = s.charCodeAt(k); };
    tag(0, "RIFF"); v.setUint32(4, 36 + 2 * n, true); tag(8, "WAVE");
    tag(12, "fmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, rate, true); v.setUint32(28, rate * 2, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
    tag(36, "data"); v.setUint32(40, 2 * n, true);
    for (let k = 0; k < n; k++) {
      const x = k < z ? 0 : Math.max(-1, Math.min(1, samples[i0 + k - z] || 0));
      v.setInt16(44 + 2 * k, x < 0 ? Math.round(x * 0x8000) : Math.round(x * 0x7fff), true);
    }
    return out;
  }

  /** What Space plays for the current word: a marked word itself; an unmarked one from where it
   * can start (the end of the previous marked word, `lo`) for up to `ms`, never past the next
   * marked word (`hi`). */
  function spaceSpan(mark, [lo, hi], ms = 3000) {
    if (mark && mark.startMs !== undefined) return [mark.startMs, mark.endMs];
    return [lo, Math.min(hi, lo + ms)];
  }

  /** The sound line under the picture: what the player is doing, or why it is not. `audio`: the
   * output's state (a Web Audio context's, `element` for the <audio> fallback, `none` before the
   * first click or key press). */
  function soundText(s) {
    if (s.error) return `sound: ${s.error}`;
    if (!s.loaded) return "sound: no clip loaded";
    const out = { none: "audio starts on the first click or key press", suspended: "audio suspended: click the page or press a key" }[s.audio] ?? `audio ${s.audio}`;
    const head = `sound: ${s.playing ? "playing" : "ready"} (${(s.durMs / 1000).toFixed(1)} s) · ${out}`;
    return s.playing ? head : `${head} · ▶ clip, or Space for the current word`;
  }

  /** A wheel event's movement along the time axis, in CSS pixels: lines (Firefox's usual mode)
   * count 16 px and pages the picture's width; the dominant axis wins, so a trackpad's horizontal
   * swipe is not lost to a small vertical part, and shift+wheel (deltaY in Chromium, deltaX in
   * Firefox) scrolls along time like a plain wheel. */
  function wheelPx(e, pageWidth) {
    const k = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? pageWidth : 1;
    const x = (e.deltaX || 0) * k, y = (e.deltaY || 0) * k;
    return Math.abs(x) > Math.abs(y) ? x : y;
  }

  globalThis.SpeechLabelPlay = { wav, spaceSpan, soundText, wheelPx };
})();
