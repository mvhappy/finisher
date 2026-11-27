// A generated flash/beep timeline (6F Task 22; spec §13.3): white frames and 1 kHz beeps that start
// at the same exact rational times, the media that carry them (a white PNG for the flashes, a WAV of
// the beeps) and the detectors that find them again. The A/V rows (`specs/av-sync.spec.ts`) play
// it in the page; the host procedures (`av-capture/README.md`) capture it from the glass and the
// speaker. It follows `fin-media::testing::sync` (the flash is a whole white frame, every other
// frame black; the beep a 1 kHz cosine burst whose first sample is its full amplitude, so its
// onset is one sample) and `fin-audio::testing`'s generated signals. Pure: it runs in Node and in
// the page; test tooling, never shipped.

/** The beep's frequency (`fin-media::testing::sync::BEEP_HZ`). */
export const BEEP_HZ = 1000;
export const RATE = 48_000;

/** Exact rationals as `n/d` (core-types `Rational`). */
interface Q {
  n: bigint;
  d: bigint;
}
const gcd = (a: bigint, b: bigint): bigint => {
  a = a < 0n ? -a : a;
  while (b !== 0n) [a, b] = [b, a % b];
  return a;
};
function q(s: string): Q {
  const m = /^(-?\d+)(?:\/(\d+))?$/.exec(s);
  if (m === null || m[2] === "0") throw new TypeError(`not a Rational: ${s}`);
  return { n: BigInt(m[1]!), d: BigInt(m[2] ?? "1") };
}
function text(n: bigint, d: bigint): string {
  const g = gcd(n, d) || 1n;
  return d / g === 1n ? `${n / g}` : `${n / g}/${d / g}`;
}
/** `t × k` exactly, or a throw when it is not an integer (an event off the frame or sample grid). */
function onGrid(t: Q, k: Q, what: string): number {
  const n = t.n * k.n;
  const d = t.d * k.d;
  if (n % d !== 0n) throw new RangeError(`${text(t.n, t.d)} s is not on the ${what} grid`);
  return Number(n / d);
}

export interface FlashBeepOptions {
  /** The timeline's frame rate (default `30`). */
  fps?: string;
  /** The first flash/beep (default `1/2` s). */
  first?: string;
  /** The time between two (default `1` s). */
  period?: string;
  /** The timeline's length (default `12` s); events start before it. */
  end?: string;
  /** Frames each flash lasts, and the beep with it (default 2). */
  flashFrames?: number;
  /** The beep's amplitude (default 0.5). */
  amp?: number;
}

export interface FlashBeepEvent {
  /** The exact start, a Rational. */
  time: string;
  seconds: number;
  /** Its first timeline frame. */
  frame: number;
  /** Its first audio sample at 48 kHz. */
  sample: number;
}

export interface FlashBeep {
  fps: string;
  end: string;
  flashFrames: number;
  /** The flash's (and beep's) length, a Rational. */
  flashDuration: string;
  beepSamples: number;
  amp: number;
  totalSamples: number;
  events: FlashBeepEvent[];
}

/** The timeline: every event lands exactly on a frame start and a 48 kHz sample (else a throw). */
export function flashBeep(o: FlashBeepOptions = {}): FlashBeep {
  const fps = q(o.fps ?? "30");
  const first = q(o.first ?? "1/2");
  const period = q(o.period ?? "1");
  const end = q(o.end ?? "12");
  const flashFrames = o.flashFrames ?? 2;
  if (!(period.n > 0n) || !(flashFrames > 0)) throw new RangeError("period and flashFrames must be positive");
  const rate: Q = { n: BigInt(RATE), d: 1n };
  const dur: Q = { n: BigInt(flashFrames) * fps.d, d: fps.n };
  const events: FlashBeepEvent[] = [];
  for (let k = 0n; ; k++) {
    // t = first + k·period
    const n = first.n * period.d + k * period.n * first.d;
    const d = first.d * period.d;
    // Until the flash would run past the end: n/d + dur ≤ end.
    if ((n * dur.d + dur.n * d) * end.d > end.n * d * dur.d) break;
    const t = { n, d };
    events.push({ time: text(n, d), seconds: Number(n) / Number(d), frame: onGrid(t, fps, "frame"), sample: onGrid(t, rate, "48 kHz sample") });
  }
  return {
    fps: text(fps.n, fps.d),
    end: text(end.n, end.d),
    flashFrames,
    flashDuration: text(dur.n, dur.d),
    beepSamples: onGrid(dur, rate, "48 kHz sample"),
    amp: o.amp ?? 0.5,
    totalSamples: onGrid(end, rate, "48 kHz sample"),
    events,
  };
}

/** A Rational's value in seconds. */
export function rationalSeconds(r: string): number {
  const t = q(r);
  return Number(t.n) / Number(t.d);
}

/** Whether timeline frame `frame` is white. */
export function isFlashFrame(tl: FlashBeep, frame: number): boolean {
  return tl.events.some((e) => frame >= e.frame && frame < e.frame + tl.flashFrames);
}

/** The beeps as one mono plane (`fin-media::testing::sync::beep`: a cosine burst, full amplitude at its first sample). */
export function beepPlane(tl: FlashBeep): Float32Array {
  const x = new Float32Array(tl.totalSamples);
  for (const e of tl.events) {
    for (let i = 0; i < tl.beepSamples && e.sample + i < x.length; i++) x[e.sample + i]! += tl.amp * Math.cos((2 * Math.PI * BEEP_HZ * i) / RATE);
  }
  return x;
}

/** The first sample of each beep in `x` (`fin-media::testing::sync::beep_onsets`): at or above half the peak, none in the `gap` samples before. */
export function beepOnsets(x: ArrayLike<number>, gap: number): number[] {
  let peak = 0;
  for (let i = 0; i < x.length; i++) peak = Math.max(peak, Math.abs(x[i]!));
  if (peak === 0) return [];
  const threshold = peak / 2;
  const onsets: number[] = [];
  let last = -Infinity;
  for (let i = 0; i < x.length; i++) {
    if (Math.abs(x[i]!) < threshold) continue;
    if (i - last > gap) onsets.push(i);
    last = i;
  }
  return onsets;
}

/**
 * The flash frames among per-frame mean lumas: those above the midpoint of black and white.
 * Deliberately not `fin-media::testing::sync::flash_frames`'s 125.5: that is the midpoint of
 * video-range Y (16–235) on decoded planes; a capture or a canvas readback here is full-range
 * RGB (0–255), whose midpoint is 127.5.
 */
export function flashFrames(means: readonly number[]): number[] {
  return means.flatMap((m, i) => (m > 127.5 ? [i] : []));
}

/** A 16-bit PCM WAV of one mono plane at 48 kHz. */
export function wav16(x: Float32Array): Uint8Array {
  const out = new Uint8Array(44 + x.length * 2);
  const v = new DataView(out.buffer);
  const ascii = (at: number, s: string) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  ascii(0, "RIFF");
  v.setUint32(4, 36 + x.length * 2, true);
  ascii(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, RATE, true);
  v.setUint32(28, RATE * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  ascii(36, "data");
  v.setUint32(40, x.length * 2, true);
  for (let i = 0; i < x.length; i++) v.setInt16(44 + 2 * i, Math.round(Math.max(-1, Math.min(1, x[i]!)) * 32767), true);
  return out;
}

const CRC = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(b: Uint8Array): number {
  let c = 0xffffffff;
  for (const x of b) c = CRC[(c ^ x) & 0xff]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** A solid-colour 8-bit RGB PNG (stored deflate blocks: no compressor needed, in Node or the page). */
export function solidPng(width: number, height: number, rgb: readonly [number, number, number]): Uint8Array {
  const row = 1 + width * 3;
  const raw = new Uint8Array(row * height);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) raw.set(rgb, y * row + 1 + x * 3);
  // zlib: header, stored blocks of at most 65535 bytes, Adler-32.
  const blocks: number[] = [0x78, 0x01];
  if (!(width > 0 && height > 0)) throw new RangeError("the PNG needs at least one pixel");
  for (let at = 0; at < raw.length; at += 65535) {
    const part = raw.subarray(at, Math.min(raw.length, at + 65535));
    const last = at + 65535 >= raw.length ? 1 : 0;
    blocks.push(last, part.length & 0xff, part.length >> 8, ~part.length & 0xff, (~part.length >> 8) & 0xff, ...part);
  }
  let a = 1;
  let b = 0;
  for (const x of raw) {
    a = (a + x) % 65521;
    b = (b + a) % 65521;
  }
  blocks.push((b >> 8) & 0xff, b & 0xff, (a >> 8) & 0xff, a & 0xff);
  const chunk = (type: string, data: Uint8Array): Uint8Array => {
    const out = new Uint8Array(12 + data.length);
    const v = new DataView(out.buffer);
    v.setUint32(0, data.length);
    for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    v.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
    return out;
  };
  const ihdr = new Uint8Array(13);
  const h = new DataView(ihdr.buffer);
  h.setUint32(0, width);
  h.setUint32(4, height);
  ihdr.set([8, 2, 0, 0, 0], 8);
  const parts = [new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", Uint8Array.from(blocks)), chunk("IEND", new Uint8Array(0))];
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
