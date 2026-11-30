// The power check's analysis (#810, spec 6 §30.7; `specs/power.spec.ts`): `pmset -g assertions`
// read into each process's assertions, the audio-output ones picked out, and a timeline after the
// player's pause summed up as how long the audio output kept the Mac from idle sleep. A paused
// player keeps its `AudioContext` running for `SUSPEND_AFTER_MS` before it suspends it; the
// check runs without the glass capture, whose own audio capture holds the output. Pure; macOS
// test tooling, never shipped.

export interface Assertion {
  pid: number;
  process: string;
  /** `PreventUserIdleSleep`, `PreventUserIdleSystemSleep`, `UserIsActive`, … */
  type: string;
  name: string;
  /** The process it was made for (`Created for PID:`), when pmset says. */
  createdFor?: number;
}

const OWNED = /^\s*pid (\d+)\((.*)\): \[0x[0-9a-fA-F]+\] \S+ (\S+) named: "(.*)"\s*$/;
const CREATED = /^\s*Created for PID: (\d+)\./;

/** The "Listed by owning process" assertions of `pmset -g assertions`. */
export function parseAssertions(text: string): Assertion[] {
  const out: Assertion[] = [];
  let listed = false;
  for (const line of text.split("\n")) {
    if (/^Listed by owning process:/.test(line)) {
      listed = true;
      continue;
    }
    if (/^\S/.test(line)) listed = false;
    if (!listed) continue;
    const m = OWNED.exec(line);
    if (m !== null) {
      out.push({ pid: Number(m[1]), process: m[2]!, type: m[3]!, name: m[4]! });
      continue;
    }
    const c = CREATED.exec(line);
    if (c !== null && out.length > 0) out[out.length - 1]!.createdFor = Number(c[1]);
  }
  return out;
}

/** The ones an audio output holds: `coreaudiod`'s, and any named for audio (Chromium's "Playing audio"). */
export function audioAssertions(a: readonly Assertion[]): Assertion[] {
  return a.filter((x) => x.process === "coreaudiod" || /audio/i.test(x.name));
}

export interface PowerSample {
  /** Seconds since the pause. */
  tS: number;
  audio: readonly Assertion[];
}

export interface PowerSummary {
  heldFromPause: boolean;
  /** The last sample with an audio-out assertion, s (null: none). */
  lastHeldS: number | null;
  /** The first sample after it with none, s (null: still held at the end, or never held). */
  releasedAtS: number | null;
  line: string;
}

export function powerSummary(samples: readonly PowerSample[]): PowerSummary {
  const held = samples.filter((s) => s.audio.length > 0);
  const heldFromPause = samples[0] !== undefined && samples[0].audio.length > 0;
  if (held.length === 0) return { heldFromPause: false, lastHeldS: null, releasedAtS: null, line: "audio-out not held after the pause" };
  const lastHeldS = held.at(-1)!.tS;
  const releasedAtS = samples.find((s) => s.tS > lastHeldS && s.audio.length === 0)?.tS ?? null;
  const from = heldFromPause ? "from the pause" : `from ${held[0]!.tS} s`;
  const line = releasedAtS === null ? `audio-out held ${from} through ${lastHeldS} s; never released` : `audio-out held ${from} until ${lastHeldS} s; released at ${releasedAtS} s`;
  return { heldFromPause, lastHeldS, releasedAtS, line };
}
