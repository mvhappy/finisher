/**
 * The server-frames provider (6F Decisions 22, 23; spec §12): frames drawn by the server's look
 * pipeline (`media.previewFrames`, lossless WebP of at most 960 px, default 640), fetched through
 * `media.url {key, file}` capability URLs and shown on the canvas. It is the scrub of the
 * fallback player and, until the compositor provider lands (Batch C), the engine's only video
 * path.
 *
 * - **Latest wins.** One `media.previewFrames` call is in flight at a time; a request that came
 *   while one was waiting replaces it (the replaced one answers `stale` at once). A frame is never
 *   drawn after a newer one was (`DrawRequest.seq`).
 * - **The last good frame stays up** (spec §12): a refused call, a file that cannot be fetched or
 *   decoded, leaves the canvas as it is; the draw answers `stale` with the time shown, and the
 *   error is a notice (once per code, through the player's log).
 * - **Playback** (`playing`): a call asks 8 consecutive frames, never past the timeline's end,
 *   and the provider keeps a batch ahead: a draw that leaves fewer than 8 frames held from where
 *   the playhead will be when a batch lands asks the next 8 in the background (one call in flight
 *   at a time, as ever). That point is the next frame while the server answers within a frame;
 *   past that, the latest answers' longest time in frames plus one (`#lead`), so a slow server's
 *   frames land fresh and the frames before them are skipped. A frame held is shown at once. A
 *   frame not held whose batch is in flight (or asked now, with none in flight) is waited for, at
 *   most `WAIT_MS`; past that, or with another batch in flight, the latest held frame before it is
 *   shown (`stale`), so the audio clock is never waited for longer than that. With nothing of the
 *   draw's state held to stand in (an edit), the draw waits for its own frame.
 * - Until 6F Task 24 a batch was every `ceil(fps / 8)`th frame and a frame between was always a
 *   stand-in: the glass run of spec 6 §30.7 saw two flashes a run a refresh late from it.
 * - **Skips** are the server's (`LookSkipped`, the look's own codes) of the time drawn.
 * - **A new state asks again.** A frame is held with the state its call was asked in
 *   (`DrawRequest.state`) and, for the time the call was for, its plan (`planJson`). A held frame
 *   answers a draw only when its plan is the draw's, or (a frame asked ahead, no plan of its own)
 *   its state is the draw's; anything else is asked again. So an edit is never shown stale: not
 *   at a time drawn before it, not at a time asked ahead before it (paused or playing), and not
 *   by a call that was in flight when it came. Playback's stale stand-in is of the draw's state too.
 */
import type { CapTarget } from "../session/cap-urls.ts";
import { type FinErrorLike, isFinError } from "../session/rpc.ts";
import { type DrawRequest, type Drawn, type FrameBytes, type FrameProvider, NO_ADAPTER, type ProviderReport, type Skipped, type Surface } from "../provider.ts";

export interface ServerFramesRpc {
  mediaPreviewFrames(p: { projectId: string; timeline: string; branch?: string; at: string[]; maxSide?: number }): Promise<unknown>;
}

export interface ServerFramesOptions {
  readonly rpc: ServerFramesRpc;
  readonly bytes: FrameBytes;
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  readonly fps: string;
  /** The timeline's end (a time past it is refused by the server); unbounded when absent. */
  readonly end?: string | undefined;
  readonly surface: Surface;
  /** WebP bytes → something `surface.show` draws (default `createImageBitmap`). */
  readonly decode?: (bytes: Uint8Array) => Promise<unknown>;
  readonly maxSide?: number;
  /** A playing draw's longest wait for its batch in flight, ms (default `WAIT_MS`). */
  readonly waitMs?: number;
  readonly onNotice?: (n: FinErrorLike) => void;
}

/** Times one call asks while playing (the server's most), and the frames kept held ahead of a playing draw. */
export const AHEAD_TIMES = 8;
/** The longest a playing draw waits for its frame's batch in flight before it shows a stand-in, ms (under a 60 Hz refresh). */
export const WAIT_MS = 10;
/** Playing batches whose answer times set the lead. */
const ANSWERS_TIMED = 4;
/** Decoded frames kept. */
const KEPT_IMAGES = 12;
/** Answered frames remembered (their keys and files). */
const KEPT_ANSWERS = 256;
const MAX_SIDE = 960;

interface Q {
  readonly n: bigint;
  readonly d: bigint;
}

const gcd = (a: bigint, b: bigint): bigint => (b === 0n ? (a < 0n ? -a : a) : gcd(b, a % b));

function parseQ(s: string): Q {
  const [n, d = "1"] = s.split("/");
  return { n: BigInt(n!), d: BigInt(d) };
}

/** Frame `k` of a timeline at `fps`, as a canonical rational (`k·d/n`, reduced). */
export function frameTime(k: number, fps: string): string {
  const q = parseQ(fps);
  const n = BigInt(k) * q.d;
  const g = gcd(n, q.n) || 1n;
  const num = n / g;
  const den = q.n / g;
  return den === 1n ? String(num) : `${num}/${den}`;
}

/** The last frame before `end` (`ceil(end · fps) − 1`). */
function lastFrame(end: string, fps: string): number {
  const e = parseQ(end);
  const f = parseQ(fps);
  const num = e.n * f.n;
  const den = e.d * f.d;
  return Number((num + den - 1n) / den) - 1;
}

interface Entry {
  readonly time: string;
  readonly frame: number | null;
  readonly target: CapTarget;
  readonly skipped: Skipped[];
  /** The plan it was asked for; undefined for a frame asked ahead (until a draw of its state takes it). */
  plan: string | undefined;
  /** The state its call was asked in. */
  readonly state: number | undefined;
}

interface Waiting {
  readonly r: DrawRequest;
  /** Undefined for a background batch (nothing to draw when it lands). */
  readonly done: ((d: Drawn) => void) | undefined;
  /** A refill ahead of the playhead: no time of it is a draw's own, so none holds a plan. */
  readonly ahead?: boolean;
}

/** A call in flight: its times, and when it has landed (answered or failed). */
interface Flying {
  readonly times: ReadonlySet<string>;
  readonly landed: Promise<void>;
}

interface Answer {
  frames?: Array<{ at?: unknown; key?: unknown; file?: unknown }>;
  skipped?: Array<{ at?: unknown; item?: unknown; kind?: unknown; code?: unknown; details?: unknown; drawn?: unknown }>;
}

/** The file an answer names (its `media.url` target). */
const fileOf = (e: Entry): string => JSON.stringify(e.target);

const defaultDecode = (b: Uint8Array): Promise<unknown> => createImageBitmap(new Blob([b as BlobPart], { type: "image/webp" }));

export class ServerFrames implements FrameProvider {
  readonly name = "serverFrames" as const;
  readonly #o: ServerFramesOptions;
  readonly #answers = new Map<string, Entry>();
  readonly #byFrame = new Map<number, Entry>();
  /** Decoded images by the file they were read from (`fileOf`): a re-answer naming it reuses it. */
  readonly #images = new Map<string, Promise<unknown>>();
  /** Shows in flight per image, and the evicted images whose close waits for them. */
  readonly #holds = new Map<Promise<unknown>, number>();
  readonly #retired = new Set<Promise<unknown>>();
  #shown: { seq: number; time: string; frame: number | null } | undefined;
  #pending: Waiting | undefined;
  #pumping = false;
  /** The call in flight: its times, and when it has landed (answered or failed). */
  #flying: Flying | undefined;
  /** The latest playing batches' answer times, ms (`#lead`). */
  readonly #answerMs: number[] = [];
  /** Settles on `close`, so no wait outlives the provider. */
  #close!: () => void;
  readonly #closing = new Promise<void>((done) => (this.#close = done));
  #closed = false;

  constructor(o: ServerFramesOptions) {
    this.#o = o;
  }

  get maxSide(): number {
    if (this.#o.maxSide !== undefined) return this.#o.maxSide;
    const side = Math.max(this.#o.surface.width, this.#o.surface.height);
    return side > 0 ? Math.min(MAX_SIDE, side) : 640;
  }

  async draw(r: DrawRequest): Promise<Drawn> {
    const hit = this.#answers.get(r.time);
    if (hit !== undefined && this.#fits(hit, r)) {
      hit.plan = r.planJson;
      this.#refill(r);
      return this.#show(r, hit, false);
    }
    // Another state's answer (an edit since): asked again; its image stays for a re-answer naming the same file.
    if (hit !== undefined) this.#forget(hit, true);
    if (r.playing) {
      // Its batch in flight (or asked now, none being): waited for, briefly.
      this.#askAhead(r);
      const flying = this.#flying;
      const ours = flying?.times.has(r.time) === true;
      if (ours) {
        const got = await this.#landed(r, flying!, this.#o.waitMs ?? WAIT_MS);
        if (got !== undefined) return got;
      }
      const near = this.#nearest(r.frame, r);
      if (near !== undefined) {
        this.#askAhead(r);
        return this.#show(r, near, true);
      }
      // Nothing of its state to stand in: its own batch, already in flight, is waited for (asking
      // it again would only double the wait).
      if (ours) return (await this.#landed(r, flying!, undefined)) ?? this.#stale(r);
    }
    return new Promise<Drawn>((done) => this.#enqueue({ r, done }));
  }

  /**
   * Waits for `flying` to land (at most `ms`, unbounded when undefined, never past a close) and
   * shows `r`'s frame if it is held then; undefined when it is not (a stale answer once closed).
   */
  async #landed(r: DrawRequest, flying: Flying, ms: number | undefined): Promise<Drawn | undefined> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const waits: Promise<void>[] = [flying.landed, this.#closing];
    if (ms !== undefined) waits.push(new Promise<void>((t) => (timer = setTimeout(t, ms))));
    await Promise.race(waits);
    clearTimeout(timer);
    if (this.#closed) return this.#stale(r);
    const landed = this.#answers.get(r.time);
    if (landed === undefined || !this.#fits(landed, r)) return undefined;
    landed.plan = r.planJson;
    this.#refill(r);
    return this.#show(r, landed, false);
  }

  report(): ProviderReport {
    return { ingest: "planes", adapter: NO_ADAPTER, lottie: "server" };
  }

  close(): void {
    this.#closed = true;
    this.#close();
    this.#pending?.done?.(this.#stale(this.#pending.r));
    this.#pending = undefined;
    for (const img of this.#images.values()) this.#retire(img);
    this.#images.clear();
  }

  #enqueue(w: Waiting): void {
    const old = this.#pending;
    if (old !== undefined) old.done?.(this.#stale(old.r));
    this.#pending = w;
    if (!this.#pumping) void this.#pump();
  }

  async #pump(): Promise<void> {
    this.#pumping = true;
    try {
      while (this.#pending !== undefined && !this.#closed) {
        const w = this.#pending;
        this.#pending = undefined;
        const times = this.#times(w.r);
        let landed!: () => void;
        this.#flying = { times: new Set(times), landed: new Promise<void>((done) => (landed = done)) };
        let failed: unknown;
        const asked = Date.now();
        let answered = false;
        try {
          await this.#ask(w, times);
          answered = true;
        } catch (e) {
          failed = e;
        } finally {
          this.#flying = undefined;
          landed();
        }
        // A playing batch's answer time sets the lead (`#lead`): the last few, the longest counts.
        // Only answered calls: a slow refusal or a timeout says nothing of how long frames take.
        if (w.r.playing && answered) {
          this.#answerMs.push(Date.now() - asked);
          if (this.#answerMs.length > ANSWERS_TIMED) this.#answerMs.shift();
        }
        if (w.done === undefined) {
          if (failed !== undefined) this.#notice(failed);
          continue;
        }
        const entry = this.#answers.get(w.r.time);
        if (failed !== undefined || entry === undefined) {
          this.#notice(failed ?? { code: "MEDIA_FETCH_FAILED", message: `the server answered no frame at ${w.r.time}`, details: { at: w.r.time } });
          w.done(this.#stale(w.r));
        } else {
          w.done(await this.#show(w.r, entry, false));
        }
      }
    } finally {
      this.#pumping = false;
    }
  }

  /** The times one call asks for `r`: it alone, or (playing, on a frame) it and the frames after it. */
  #times(r: DrawRequest): string[] {
    if (!r.playing || frameTime(r.frame, this.#o.fps) !== r.time) return [r.time];
    const last = this.#last();
    const out: string[] = [];
    for (let i = 0; i < AHEAD_TIMES; i++) {
      const k = r.frame + i;
      if (k > last && out.length > 0) break;
      out.push(frameTime(k, this.#o.fps));
    }
    return out;
  }

  #last(): number {
    return this.#o.end === undefined ? Number.POSITIVE_INFINITY : lastFrame(this.#o.end, this.#o.fps);
  }

  /**
   * Playing: keeps a batch ahead. With fewer than `AHEAD_TIMES` frames of `r`'s state held from
   * where the playhead will be when a batch lands (the next frame, or `r.frame` plus the lead) and
   * no call in flight or waiting, asks the next ones, from the first not held, in the background.
   */
  #refill(r: DrawRequest): void {
    if (!r.playing || this.#pumping || this.#pending !== undefined || this.#closed) return;
    const lead = this.#lead();
    const last = this.#last();
    // The first frame not held from where the playhead will be when a batch lands.
    const from = r.frame + Math.max(1, lead);
    let k = from;
    for (let e = this.#byFrame.get(k); e !== undefined && e.state === r.state && k <= last; e = this.#byFrame.get(k)) k++;
    if (k > last || k - from >= AHEAD_TIMES) return;
    this.#enqueue({ r: { ...r, frame: k, time: frameTime(k, this.#o.fps) }, done: undefined, ahead: true });
  }

  /** A background batch for a playing draw of a frame not held: from it, or past it by the lead. */
  #askAhead(r: DrawRequest): void {
    if (this.#pumping || this.#pending !== undefined) return;
    const lead = this.#lead();
    const k = Math.min(r.frame + lead, this.#last());
    if (k === r.frame) return this.#enqueue({ r, done: undefined });
    this.#enqueue({ r: { ...r, frame: k, time: frameTime(k, this.#o.fps) }, done: undefined, ahead: true });
  }

  /**
   * Frames the playhead passes while a batch is answered: none while the server answers within a
   * frame; else the latest answers' longest time in frames, plus one for the read and decode. A
   * slow server's batches start there, so what they bring lands ahead of the playhead and is drawn
   * fresh (frames before it are skipped).
   */
  #lead(): number {
    const ms = Math.max(0, ...this.#answerMs);
    const q = parseQ(this.#o.fps);
    const frameMs = (1000 * Number(q.d)) / Number(q.n);
    return ms < frameMs ? 0 : Math.floor(ms / frameMs) + 1;
  }

  async #ask(w: Waiting, times: string[]): Promise<void> {
    const r = w.r;
    const o = this.#o;
    const a = (await o.rpc.mediaPreviewFrames({ projectId: o.projectId, timeline: o.timeline, branch: o.branch, at: times, maxSide: this.maxSide })) as Answer;
    const frames = a.frames ?? [];
    const skipped = (a.skipped ?? []).filter((s) => typeof s.at === "string" && typeof s.item === "string" && typeof s.code === "string");
    times.forEach((time, i) => {
      const f = frames.length === times.length ? frames[i] : frames.find((x) => x.at === time);
      if (f === undefined || typeof f.key !== "string" || typeof f.file !== "string") return;
      const frame = times.length === 1 ? r.frame : r.frame + i;
      const own = skipped.filter((s) => s.at === time || s.at === f.at);
      const entry: Entry = {
        time,
        frame: frameTime(frame, o.fps) === time ? frame : null,
        target: { key: f.key, file: f.file },
        skipped: own.map((s) => ({ at: time, item: s.item as string, kind: String(s.kind), code: s.code as string, details: (s.details ?? {}) as Record<string, unknown>, ...(s.drawn === true ? { drawn: true } : {}) })),
        plan: i === 0 && w.ahead !== true ? r.planJson : undefined,
        state: r.state,
      };
      this.#remember(entry);
    });
  }

  #remember(e: Entry): void {
    // A new answer for a time replaces the old one; its image goes only when the file differs.
    const old = this.#answers.get(e.time);
    if (old !== undefined) this.#forget(old, fileOf(old) === fileOf(e));
    this.#answers.set(e.time, e);
    if (e.frame !== null) this.#byFrame.set(e.frame, e);
    while (this.#answers.size > KEPT_ANSWERS) {
      const old = this.#answers.values().next().value!;
      this.#forget(old);
    }
  }

  /** Drops `e`, and its image unless `keepImage` (the kept images' bound still applies). */
  #forget(e: Entry, keepImage = false): void {
    if (this.#answers.get(e.time) === e) this.#answers.delete(e.time);
    if (e.frame !== null && this.#byFrame.get(e.frame) === e) this.#byFrame.delete(e.frame);
    if (keepImage) return;
    const img = this.#images.get(fileOf(e));
    this.#images.delete(fileOf(e));
    if (img !== undefined) this.#retire(img);
  }

  /** Closes an image no longer kept, once no show holds it. */
  #retire(img: Promise<unknown>): void {
    if ((this.#holds.get(img) ?? 0) > 0) this.#retired.add(img);
    else void img.then(close, () => undefined);
  }

  #release(img: Promise<unknown>): void {
    const n = (this.#holds.get(img) ?? 1) - 1;
    if (n > 0) return void this.#holds.set(img, n);
    this.#holds.delete(img);
    if (this.#retired.delete(img)) void img.then(close, () => undefined);
  }

  /** Whether held frame `e` is the picture `r` asks for: its plan, or (asked ahead) its state. */
  #fits(e: Entry, r: DrawRequest): boolean {
    return e.plan === undefined ? e.state === r.state : e.plan === r.planJson;
  }

  /** The latest held frame at or before `frame` of `r`'s state, not behind the one shown. */
  #nearest(frame: number, r: DrawRequest): Entry | undefined {
    let best: Entry | undefined;
    for (const [k, e] of this.#byFrame) if (k <= frame && e.state === r.state && (best === undefined || k > best.frame!)) best = e;
    const shown = this.#shown?.frame;
    return best !== undefined && shown !== null && shown !== undefined && best.frame! < shown ? undefined : best;
  }

  #image(e: Entry): Promise<unknown> {
    let img = this.#images.get(fileOf(e));
    if (img === undefined) {
      img = this.#o.bytes.readAll(e.target).then((b) => (this.#o.decode ?? defaultDecode)(b));
      this.#images.set(fileOf(e), img);
      while (this.#images.size > KEPT_IMAGES) {
        const [t, old] = this.#images.entries().next().value!;
        this.#images.delete(t);
        this.#retire(old);
      }
    }
    return img;
  }

  async #show(r: DrawRequest, e: Entry, nearest: boolean): Promise<Drawn> {
    const held = this.#image(e);
    this.#holds.set(held, (this.#holds.get(held) ?? 0) + 1);
    try {
      let img: unknown;
      try {
        img = await held;
      } catch (err) {
        this.#forget(e);
        this.#notice(err);
        return this.#stale(r);
      }
      if (this.#closed || (this.#shown !== undefined && this.#shown.seq > r.seq)) return this.#stale(r);
      this.#o.surface.show(img);
      this.#shown = { seq: r.seq, time: e.time, frame: e.frame };
      return { seq: r.seq, time: e.time, frame: e.frame, stale: nearest, skipped: e.skipped };
    } finally {
      this.#release(held);
    }
  }

  #stale(r: DrawRequest): Drawn {
    return { seq: r.seq, time: this.#shown?.time ?? null, frame: this.#shown?.frame ?? null, stale: true, skipped: [] };
  }

  #notice(e: unknown): void {
    const n: FinErrorLike = isFinError(e) ? e : { code: "MEDIA_FETCH_FAILED", message: `a server frame could not be had: ${String((e as Error)?.message ?? e)}`, details: { what: "previewFrames" } };
    this.#o.onNotice?.(n);
  }
}

function close(img: unknown): void {
  (img as { close?: () => void } | null)?.close?.();
}
