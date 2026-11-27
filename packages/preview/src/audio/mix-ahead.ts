/**
 * Mix-ahead (6F Decision 14, Owner question 4): when the worklet's quantum costs too much, the
 * render worker mixes instead, about 100 ms ahead, with the same worklet `.wasm` and the same
 * copy loop ([`MixerCore`]), into a stereo output span the worklet only copies from (its `play`
 * mode). The player reports it as `audioPath: mixAhead`.
 *
 * **The budget** (spec §14): a quantum's p99 cost over a 10 s window (3,750 quanta) must stay at
 * or under 0.5 ms. WSOLA costs about 40 ms of CPU per output second per stretched item, so eight
 * stretched items are about 0.85 ms a quantum: [`QuantumBudget`] keeps the window and says when
 * it is passed. The costs come from the worklet when its scope has a clock (`performance`, the
 * processor's status block); where it has none, [`measureQuanta`] times the same loop here, on
 * the same plan and rings, as the estimate.
 */
import { PcmSpan, RATE } from "./pcm-ring.ts";
import { COST_COUNT, COST_SLOTS, MixerCore, QUANTUM, type SourceRing, STATUS_WORDS, type WorkletExports } from "./worklet.ts";

export const QUANTUM_BUDGET_US = 500;
/** 10 s of quanta. */
export const BUDGET_WINDOW = (10 * RATE) / QUANTUM;
/** Quanta measured before the budget is judged (1 s). */
export const BUDGET_MIN = Math.ceil(RATE / QUANTUM);
/** How far ahead the render worker mixes (100 ms). */
export const AHEAD_FRAMES = RATE / 10;

export type AudioPath = "worklet" | "mixAhead";

/** The p99 of the last [`BUDGET_WINDOW`] quantum costs (µs) against [`QUANTUM_BUDGET_US`]. */
export class QuantumBudget {
  readonly #costs: Float64Array;
  #n = 0;
  readonly budgetUs: number;

  constructor(budgetUs = QUANTUM_BUDGET_US, window = BUDGET_WINDOW) {
    this.budgetUs = budgetUs;
    this.#costs = new Float64Array(window);
  }

  add(us: number): void {
    this.#costs[this.#n % this.#costs.length] = us;
    this.#n++;
  }

  get count(): number {
    return Math.min(this.#n, this.#costs.length);
  }

  percentile(p: number): number {
    const n = this.count;
    if (n === 0) return 0;
    const sorted = this.#costs.slice(0, n).sort();
    return sorted[Math.min(n - 1, Math.floor(p * n))]!;
  }

  p99(): number {
    return this.percentile(0.99);
  }

  /** Whether the window is long enough to judge and its p99 passes the budget. */
  over(): boolean {
    return this.count >= BUDGET_MIN && this.p99() > this.budgetUs;
  }

  /** The path the player takes on this evidence. */
  path(): AudioPath {
    return this.over() ? "mixAhead" : "worklet";
  }
}

/**
 * The worklet's measured costs from its status block (`STATUS_BYTES`), newest last, into
 * `budget`; answers how many were new since `seen`.
 */
export function readCosts(status: SharedArrayBuffer, budget: QuantumBudget, seen: number): number {
  const head = new Int32Array(status, 0, STATUS_WORDS);
  const costs = new Float32Array(status, STATUS_WORDS * 4, COST_SLOTS);
  const n = Atomics.load(head, COST_COUNT);
  for (let k = Math.max(seen, n - COST_SLOTS); k < n; k++) budget.add(costs[k % COST_SLOTS]!);
  return n;
}

/** Times `quanta` mixed quanta of `core` on this thread (priming quanta are run, not counted). */
export function measureQuanta(core: MixerCore, quanta: number, budget: QuantumBudget, now: () => number = () => performance.now()): void {
  const l = new Float32Array(QUANTUM);
  const r = new Float32Array(QUANTUM);
  let done = 0;
  let guard = 0;
  while (done < quanta && guard++ < 50 * quanta) {
    const t = now();
    const st = core.quantum(l, r);
    const us = (now() - t) * 1000;
    if (st === 0) {
      budget.add(us);
      done++;
    }
  }
}

/** The render worker's mixer for the mix-ahead path, over its own instance of the worklet `.wasm`. */
export class MixAhead {
  readonly core: MixerCore;
  /** The mixed output by timeline sample, shared with the worklet (`play {out, at}`). */
  readonly out: PcmSpan;
  readonly #ahead: number;
  readonly #l = new Float32Array(QUANTUM);
  readonly #r = new Float32Array(QUANTUM);
  readonly #planes = [this.#l, this.#r];

  constructor(exports: WorkletExports, ahead = AHEAD_FRAMES) {
    this.core = new MixerCore(exports);
    this.#ahead = ahead;
    this.out = PcmSpan.create(2, Math.max(4 * ahead, RATE / 2));
  }

  /** A plan and its sources, mixed from timeline sample `sample`. */
  load(planJson: string, sources: readonly SourceRing[], sample: number): void {
    this.core.load(planJson, sources);
    this.seek(sample);
  }

  /**
   * Restarts at timeline sample `sample`: the output span empties there. The span's frame
   * numbers are 32-bit (`pcm-ring.ts`), so mix-ahead plays timelines up to 2³² samples
   * (≈ 24.85 h at 48 kHz); a seek past that is refused.
   */
  seek(sample: number): void {
    if (!(sample >= 0 && sample < 2 ** 32)) throw { code: "INVALID_ARGUMENT", message: "mix-ahead plays timeline samples below 2^32 (24.85 h at 48 kHz)", details: { sample } };
    this.core.seek(sample);
    this.out.reset(sample);
  }

  /**
   * Mixes until the output reaches `ahead` frames past `played` (the timeline sample the worklet
   * has reached), at most `maxQuanta` quanta (priming included) per call; answers the quanta run.
   */
  pump(played: number, maxQuanta = 64): number {
    let n = 0;
    while (this.out.hi < played + this.#ahead && n < maxQuanta) {
      n++;
      if (this.core.quantum(this.#l, this.#r) === 0) this.out.append(this.#planes, QUANTUM);
    }
    return n;
  }
}
