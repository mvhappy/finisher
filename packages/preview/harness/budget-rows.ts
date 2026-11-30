// The latency and budget rows' page side (6F Task 22, `specs/budgets.spec.ts`, `specs/av-sync.spec.ts`):
// the shipped player (`mount`) over the wire client, with what the page itself can see beside it:
// its own rAF timestamps, the player's frame events, and a tap on the mixer's output that finds the
// flash/beep timeline's beeps in what is played (the `fin-mixer` node is found when `WorkletAudio`
// makes it; the tap is a worklet of its own after it). The rows return raw measurements; the
// specs turn them into rows (`budgets.ts`). Test tooling, never shipped.
import { measureQuanta, QuantumBudget } from "./audio/mix-ahead.ts";
import { instantiate, MixerCore, QUANTUM } from "./audio/worklet.ts";
import { tone, wholeRing } from "./audio-rows.ts";
import { AudioClock } from "./clock/scheduler.ts";
import { mount } from "./mount.ts";
import type { Player, PlayerReport } from "./player.ts";
import type { FrameSeen } from "./player-rows.ts";
import { connect, type WireClient } from "./rpc/ws-client.ts";

export interface BudgetMount {
  ws: string;
  projectId: string;
  timeline: string;
  /** The canvas's pixel size (the composite's output). */
  width: number;
  height: number;
  /** Its CSS size (default the pixel size). */
  cssWidth?: number;
  cssHeight?: number;
  /** The providers the player is offered (default the player's own order). */
  providers?: Array<"compositor" | "serverFrames">;
  /** Time each composite on the GPU (`PlayerOptions.gpuTiming`, #860). */
  gpuTiming?: boolean;
}

export interface Beep {
  /** The context frame of the beep's first sample. */
  frame: number;
  /** When that sample is heard (performance ms, through `getOutputTimestamp`). */
  perfMs: number;
}

export interface Played {
  rafs: number[];
  frames: FrameSeen[];
  beeps: Beep[];
  tapped: boolean;
  /** Timeline seconds played (the scheduler's position at the pause). */
  played: number;
  startedAt: number;
  stoppedAt: number;
  report: PlayerReport;
  /**
   * The context's `outputLatency` and `baseLatency` at the run's end, and the mean `contextTime ×
   * 1000 − performanceTime` over the run's distinct `getOutputTimestamp` pairs (#810), ms; null
   * where the browser has no such field or no pair came.
   */
  audio: { outputLatencyMs: number | null; baseLatencyMs: number | null; timestampOffsetMs: number | null; pairs: number };
}

/** How a run ends: `suspend` suspends the context after the pause (the long-pause path, #810). */
export interface PlayOptions {
  suspend?: boolean;
}

const RATE = 48_000;
/** Silence is exactly 0 in the timeline's mix; a beep's first sample is its full amplitude. */
const TAP = `
class BeepTap extends AudioWorkletProcessor {
  constructor() { super(); this.last = -1e12; }
  process(inputs, outputs) {
    const ins = inputs[0];
    if (ins !== undefined && ins.length > 0) {
      const n = ins[0].length;
      for (let i = 0; i < n; i++) {
        let v = 0;
        for (const c of ins) v = Math.max(v, Math.abs(c[i]));
        if (v < 0.05) continue;
        const f = currentFrame + i;
        if (f - this.last > sampleRate / 4) this.port.postMessage({ frame: f });
        this.last = f;
      }
    }
    for (const out of outputs) for (const c of out) c.fill(0);
    return true;
  }
}
registerProcessor("fin-beep-tap", BeepTap);
`;

interface Live {
  client: WireClient;
  player: Player;
  canvas: HTMLCanvasElement;
  frames: FrameSeen[];
  mixer: { ctx: AudioContext; node: AudioWorkletNode } | undefined;
  beeps: Beep[];
  tap?: AudioWorkletNode;
  /** The timer that feeds the tap's clock a timestamp pair every few ms (`attachTap`). */
  feed?: ReturnType<typeof setInterval>;
}
let live: Live | undefined;
const need = (): Live => {
  if (live === undefined) throw new Error("no player is mounted");
  return live;
};

/** Mounts the engine player; the `fin-mixer` node `WorkletAudio.open` makes is kept for the tap. */
async function mountPlayer(o: BudgetMount): Promise<PlayerReport> {
  if (live !== undefined) throw new Error("a player is mounted already");
  const ticket = window.__finTicket;
  if (ticket === undefined) throw new Error("the spec exposes __finTicket");
  const client = connect({ url: o.ws, ticket: () => ticket() });
  const canvas = document.createElement("canvas");
  canvas.width = o.width;
  canvas.height = o.height;
  Object.assign(canvas.style, { position: "fixed", left: "0", top: "0", width: `${o.cssWidth ?? o.width}px`, height: `${o.cssHeight ?? o.height}px` });
  document.body.append(canvas);
  const Native = globalThis.AudioWorkletNode;
  let mixer: Live["mixer"];
  class Spy extends Native {
    constructor(ctx: BaseAudioContext, name: string, opts?: AudioWorkletNodeOptions) {
      super(ctx, name, opts);
      if (name === "fin-mixer") mixer = { ctx: ctx as AudioContext, node: this };
    }
  }
  globalThis.AudioWorkletNode = Spy;
  let player: Player;
  try {
    player = await mount({ canvas, rpc: client, projectId: o.projectId, branch: "main", timeline: o.timeline, ...(o.providers === undefined ? {} : { providers: o.providers }), ...(o.gpuTiming === true ? { gpuTiming: true } : {}) });
  } finally {
    globalThis.AudioWorkletNode = Native;
  }
  const frames: FrameSeen[] = [];
  player.on("frame", (e) => frames.push({ ...(e as Omit<FrameSeen, "at">), at: performance.now() }));
  live = { client, player, canvas, frames, mixer, beeps: [] };
  return player.report();
}

/** The tap after the mixer: each beep's first sample, as a context frame and the time it is heard. */
async function attachTap(l: Live): Promise<void> {
  if (l.mixer === undefined || l.tap !== undefined) return;
  const { ctx, node } = l.mixer;
  const url = URL.createObjectURL(new Blob([TAP], { type: "text/javascript" }));
  try {
    await ctx.audioWorklet.addModule(url);
  } finally {
    URL.revokeObjectURL(url);
  }
  const tap = new AudioWorkletNode(ctx, "fin-beep-tap", { numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1] });
  // Each beep is mapped to performance time through the averaged clock (`AudioClock`), not one raw
  // `getOutputTimestamp` pair: on Windows a single pair is off the true line by up to ±5 ms (6F Task
  // 25), which spread the beeps' mapping past this row's 5 ms bound. The clock is fed every 5 ms
  // (it averages the pairs it has seen), so its average is full from the first beep, not only after
  // a pair per beep has been taken.
  const clock = new AudioClock(ctx);
  l.feed = setInterval(() => clock.at(performance.now()), 5);
  tap.port.onmessage = (e: MessageEvent<{ frame: number }>) => {
    const now = performance.now();
    const heard = clock.at(now);
    if (heard === undefined) return;
    l.beeps.push({ frame: e.data.frame, perfMs: now + (e.data.frame / ctx.sampleRate - heard) * 1000 });
  };
  node.connect(tap);
  tap.connect(ctx.destination);
  l.tap = tap;
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const seconds = (r: string): number => {
  const [n, d = "1"] = r.split("/");
  return Number(n) / Number(d);
};

const ms = (x: number | undefined): number | null => (typeof x === "number" && Number.isFinite(x) ? x * 1000 : null);

/** Every new `getOutputTimestamp` pair's `contextTime × 1000 − performanceTime` until `stop`, read every 10 ms. */
function samplePairs(ctx: AudioContext | undefined): () => { timestampOffsetMs: number | null; pairs: number } {
  const offsets: number[] = [];
  let last: number | undefined;
  const timer = setInterval(() => {
    const ts = ctx?.getOutputTimestamp();
    const c = ts?.contextTime ?? 0;
    if (!(c > 0) || c === last) return;
    last = c;
    offsets.push(c * 1000 - (ts?.performanceTime ?? 0));
  }, 10);
  return () => {
    clearInterval(timer);
    return { timestampOffsetMs: offsets.length === 0 ? null : offsets.reduce((a, x) => a + x, 0) / offsets.length, pairs: offsets.length };
  };
}

/** Plays from 0 for `forSeconds` of timeline, recording every rAF, frame event and beep; then pauses. */
async function play(forSeconds: number, o: PlayOptions = {}): Promise<Played> {
  const l = need();
  await attachTap(l);
  await l.player.seek("0");
  l.frames.length = 0;
  l.beeps.length = 0;
  const rafs: number[] = [];
  let on = true;
  const loop = (ts: number): void => {
    if (!on) return;
    rafs.push(ts);
    requestAnimationFrame(loop);
  };
  const startedAt = performance.now();
  const pairs = samplePairs(l.mixer?.ctx);
  l.player.play();
  requestAnimationFrame(loop);
  // Until the audio clock has run `forSeconds` (the scheduler's frames say how far it is).
  const deadline = startedAt + forSeconds * 1000 + 30_000;
  while (performance.now() < deadline) {
    const last = l.frames.at(-1);
    if (last !== undefined && last.time !== null && seconds(last.time) >= forSeconds) break;
    if (l.player.report().state === "ended") break;
    await sleep(50);
  }
  const stoppedAt = performance.now();
  on = false;
  const sampled = pairs();
  l.player.pause();
  const ctx = l.mixer?.ctx;
  const audio = { outputLatencyMs: ms(ctx?.outputLatency), baseLatencyMs: ms(ctx?.baseLatency), ...sampled };
  if (o.suspend === true) await ctx?.suspend();
  const report = l.player.report();
  const lastTime = l.frames.at(-1)?.time;
  return { rafs, frames: [...l.frames], beeps: [...l.beeps], tapped: l.tap !== undefined, played: lastTime == null ? 0 : seconds(lastTime), startedAt, stoppedAt, report, audio };
}

/**
 * `n` short plays from 0 (`playMs` each, then a pause and `gapMs`), before the measured runs, so
 * a glass check runs after many plays after a pause (#810); with `suspend` each pause suspends
 * the context, so each play resumes it (the path a long pause or a hidden page takes).
 */
async function cycle(n: number, o: PlayOptions & { playMs?: number; gapMs?: number } = {}): Promise<{ cycles: number; suspended: number }> {
  const l = need();
  await attachTap(l);
  let suspended = 0;
  for (let k = 0; k < n; k++) {
    await l.player.seek("0");
    l.player.play();
    await sleep(o.playMs ?? 600);
    l.player.pause();
    if (o.suspend === true && l.mixer !== undefined) {
      await l.mixer.ctx.suspend();
      suspended++;
    }
    await sleep(o.gapMs ?? 200);
  }
  return { cycles: n, suspended };
}

/** Seeks each of `times` in turn: the time from the call to the drawn frame (the seek's own promise), ms. */
async function scrub(times: string[]): Promise<{ ms: number[]; shown: Array<string | null>; report: PlayerReport }> {
  const l = need();
  const ms: number[] = [];
  const shown: Array<string | null> = [];
  for (const t of times) {
    const t0 = performance.now();
    await l.player.seek(t);
    ms.push(performance.now() - t0);
    shown.push(l.frames.at(-1)?.time ?? null);
  }
  return { ms, shown, report: l.player.report() };
}

/**
 * §14's quantum row: 128-frame quanta of 8 items, each with the A0 chain's effects (`05-chain`:
 * EQ, compressor, gate, de-esser), unstretched and all stretched, over the plan's whole length
 * (0–4 s: 1,500 quanta, every one of them mixing), on this thread (Chromium's worklet scope has no
 * clock to time itself; Task 14's row says so too).
 */
async function quantum(chainJson: string): Promise<{ where: string; rows: Array<{ stretched: number; quanta: number; p50Us: number; p99Us: number; maxUs: number }> }> {
  const chain = (JSON.parse(chainJson) as { plan: { from: string; to: string; items: Record<string, unknown>[] } }).plan;
  const base = chain.items[0]!;
  const planOf = (stretched: number): string => JSON.stringify({ ...chain, items: Array.from({ length: 8 }, (_, i) => ({ ...base, item: `c${i}`, sourceFrom: `${i}/2`, speed: i < stretched ? "3/2" : "1" })) });
  const span = seconds(chain.to) - seconds(chain.from);
  const whole = [wholeRing(base.asset as string, tone(14 * RATE))];
  const module = await WebAssembly.compileStreaming(fetch("wasm/fin_wasm_worklet.wasm"));
  const rows = [];
  for (const stretched of [0, 8]) {
    const core = new MixerCore(instantiate(module));
    core.load(planOf(stretched), whole);
    const b = new QuantumBudget();
    measureQuanta(core, Math.round((span * RATE) / QUANTUM), b);
    rows.push({ stretched, quanta: b.count, p50Us: b.percentile(0.5), p99Us: b.p99(), maxUs: b.percentile(1) });
  }
  return { where: "page", rows };
}

async function close(): Promise<void> {
  const l = live;
  live = undefined;
  if (l === undefined) return;
  if (l.feed !== undefined) clearInterval(l.feed);
  l.tap?.disconnect();
  await l.player.close();
  l.client.close();
  l.canvas.remove();
}

/** The mixer's context state and the page's visibility (the power check, `specs/power.spec.ts`). */
function audioState(): { context: AudioContextState | "none"; visibility: DocumentVisibilityState } {
  return { context: live?.mixer?.ctx.state ?? "none", visibility: document.visibilityState };
}

export const budgetRows = { mount: mountPlayer, play, cycle, scrub, quantum, audioState, close };
export type BudgetRows = typeof budgetRows;
