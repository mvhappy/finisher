/**
 * The audio feeder (6F Decision 13), in the render worker: it keeps each asset's [`PcmRing`]
 * filled with the source frames the plan's items read over **[playhead − 1 s, playhead + 7 s]**,
 * one ring span per read cursor (an item; cursors whose spans overlap share one), from the
 * asset's source:
 *
 * - an asset with video: its **Opus proxy track** (recipe v2), decoded by `AudioDecoder` and
 *   **trimmed by the track's edit list in our code** ([`OpusProxyReader`]: `priming` decoded
 *   samples dropped, `segment` kept; the `OpusHead` the demuxer gives has pre-skip 0, so the
 *   browser's decoder trims nothing);
 * - an audio-only asset (no proxy exists): its **`pcm48` entry** ([`Pcm48Reader`]: `media.pcm
 *   {wait: false}` until ready, then each 8 MiB chunk through `media.url` and `CapUrls`).
 *
 * A span reaches `margin` (0.75 s) of source beyond each end of what the window plays, for the
 * mixer's pre-roll after a seek (about 500 ms of source) and a stretched item's look-ahead. The
 * mixer reads what the worklet copies out of these rings (`worklet.ts`); a frame they do not hold
 * is an underrun, counted and reported there.
 */
import type { FinErrorLike } from "../session/rpc.ts";
import { type Interval, MAX_SPANS, PcmRing, type PcmSpan, RATE } from "./pcm-ring.ts";
import type { SourceRing } from "./worklet.ts";

/** An asset's canonical 48 kHz PCM, read in pieces. */
export interface SourceReader {
  readonly channels: 1 | 2;
  /** Frames, `-1` until known (a read that comes back short sets it). */
  readonly total: number;
  /** Frames `[from, to)` planar, one array per channel; shorter only at the source's end. */
  read(from: number, to: number, signal: AbortSignal): Promise<Float32Array[]>;
}

/** What the feeder reads of an `AudioPlan` (fin-core's JSON, rationals as `"n/d"` strings). */
export interface AudioPlanLike {
  readonly from: string;
  readonly to: string;
  readonly items: ReadonlyArray<{ readonly item: string; readonly asset: string; readonly from: string; readonly to: string; readonly sourceFrom: string; readonly speed: string }>;
}

/** `PREVIEW_STALLED {what: audio}` and the other notices the feeder raises (never thrown). */
export interface FeederNotice {
  readonly code: string;
  readonly message: string;
  readonly details: Record<string, unknown>;
}

export interface FeederOptions {
  /**
   * The reader of an asset (`sourcesFor`); a rejection leaves the asset out (missing, as natively).
   * `signal` aborts at `close`. `making` is called when the asset's audio turns out to be still
   * being made (its own `PREVIEW_STALLED {reason: making}` is the source's to raise): `setPlan`
   * then stops waiting for it.
   */
  readonly open: (asset: string, signal: AbortSignal, making: () => void) => Promise<SourceReader>;
  /**
   * An asset that opened after `setPlan` answered (its audio was still being made, or slow to
   * open): post it to the worklet (`{type: "source"}`, `MixerCore.addSource`). Called once its
   * spans around the playhead are filled (a pump), never with an empty ring.
   */
  readonly onSource?: (s: SourceRing) => void;
  /**
   * How long at most `setPlan` waits for a new asset that is opening (not being made) before it
   * answers without it (2 s): past it the asset is `PREVIEW_STALLED {reason: source}`, missing from
   * the mix until it opens.
   */
  readonly openGraceMs?: number;
  /** A ring's buffers changed: post them to the worklet (`{type: "spans"}`). */
  readonly onSpans?: (asset: string, spans: readonly PcmSpan[]) => void;
  readonly onNotice?: (n: FeederNotice) => void;
  /** Seconds of timeline kept behind and ahead of the playhead (1 and 7). */
  readonly behind?: number;
  readonly ahead?: number;
  /** Seconds of source beyond each end of a cursor's span (0.75). */
  readonly margin?: number;
  /** Frames per source read (0.5 s). */
  readonly block?: number;
}

/** `"n/d"` (or `"n"`) as a number of seconds. */
export function seconds(r: string): number {
  const slash = r.indexOf("/");
  return slash < 0 ? Number(r) : Number(r.slice(0, slash)) / Number(r.slice(slash + 1));
}

interface Cursor extends Interval {
  readonly asset: string;
  readonly item: string;
  /** Seconds of timeline between the playhead and the item's part in the window (for ranking). */
  readonly distance: number;
}

interface Source {
  readonly ring: PcmRing;
  readonly reader: SourceReader;
  wanted: Array<{ span: PcmSpan; want: Interval }>;
}

export class AudioFeeder {
  readonly #o: FeederOptions;
  readonly #behind: number;
  readonly #ahead: number;
  readonly #margin: number;
  readonly #block: number;
  #plan: AudioPlanLike | undefined;
  readonly #sources = new Map<string, Source>();
  #cursors: Cursor[] = [];
  #abort = new AbortController();
  #pumping: Promise<void> | undefined;
  #again = false;
  /**
   * Assets opening: `settled` once open, failed or known to be still being made; `until`, the
   * time (`Date.now()`) past which no plan waits for it; `told`, its grace notice raised.
   */
  readonly #opening = new Map<string, { settled: Promise<void>; making: boolean; until: number; told: boolean }>();
  readonly #told = new Map<string, number>();
  #playhead: number | undefined;

  constructor(o: FeederOptions) {
    this.#o = o;
    this.#behind = o.behind ?? 1;
    this.#ahead = o.ahead ?? 7;
    this.#margin = o.margin ?? 0.75;
    this.#block = o.block ?? RATE / 2;
  }

  /**
   * A new plan: opens the assets it has not seen (one ring each) and answers the mixer's sources:
   * those that opened. It waits for each asset that is opening, at most `openGraceMs`, but not for
   * one still being made (a `pcm48` or a proxy a job is making): that never holds up the rest. One
   * not in the answer comes later through `onSource`, and its items are missing from the mix until
   * then (#966: on a loaded host a ready proxy took up to 0.7 s to open, past a 200 ms grace).
   */
  async setPlan(plan: AudioPlanLike): Promise<SourceRing[]> {
    this.#plan = plan;
    const assets = [...new Set(plan.items.map((i) => i.asset))];
    const signal = this.#abort.signal;
    for (const asset of assets) {
      if (this.#sources.has(asset) || this.#opening.has(asset)) continue;
      let settle: () => void = () => undefined;
      const entry = { settled: new Promise<void>((done) => (settle = done)), making: false, until: Date.now() + (this.#o.openGraceMs ?? 2000), told: false };
      const making = (): void => {
        entry.making = true;
        settle();
      };
      void this.#o.open(asset, signal, making).then(
        (reader) => {
          this.#opening.delete(asset);
          settle();
          if (signal.aborted) return;
          const ring = new PcmRing(asset, reader.channels);
          if (reader.total >= 0) ring.setTotal(reader.total);
          this.#sources.set(asset, { ring, reader, wanted: [] });
          if (!this.#answered.has(asset)) return;
          // Late: lay its spans out at the playhead and fill them (its own spans only: the shared
          // pump runs on while the playhead moves), then hand it to the mixer, as `setPlan`'s
          // answer is handed over filled. Handed over empty, the mixer's next quantum would read
          // nothing of it: an underrun of a source that was only late (#966).
          if (this.#playhead !== undefined) this.setPlayhead(this.#playhead);
          const hand = (): void => {
            // A newer plan answered meanwhile: it handed this asset over itself, or has none of it.
            if (signal.aborted || !this.#answered.has(asset)) return;
            if (this.#plan?.items.some((i) => i.asset === asset)) this.#o.onSource?.({ asset, channels: ring.channels, spans: ring.spans });
          };
          void this.#fillAsset(asset, signal).then(hand, hand);
          void this.pump();
        },
        (e: unknown) => {
          this.#opening.delete(asset);
          settle();
          if (signal.aborted) return;
          this.#notice("PREVIEW_STALLED", `asset ${asset} has no audio source here: it is missing from the mix`, { what: "audio", asset, reason: "source", millis: 0, cause: (e as Partial<FinErrorLike>).code ?? String(e) });
        },
      );
      this.#opening.set(asset, entry);
    }
    // Each opening asset is waited for until its own grace ends (a later plan does not wait again).
    const waiting = assets.flatMap((a) => this.#opening.get(a) ?? []);
    const waitMs = Math.max(0, ...waiting.map((o) => o.until - Date.now()));
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([Promise.all(waiting.map((o) => o.settled)), new Promise<void>((done) => (timer = setTimeout(done, waitMs)))]);
    clearTimeout(timer);
    if (signal.aborted) return [];
    for (const asset of assets) {
      const o = this.#opening.get(asset);
      if (o === undefined || o.making || o.told) continue;
      o.told = true;
      this.#notice("PREVIEW_STALLED", `the audio of asset ${asset} is not open yet: it is missing from the mix until it is`, { what: "audio", asset, reason: "source", millis: this.#o.openGraceMs ?? 2000 });
    }
    const ready = assets.flatMap((asset) => {
      const s = this.#sources.get(asset);
      return s === undefined ? [] : [{ asset, channels: s.ring.channels, spans: s.ring.spans }];
    });
    // The ones not in this answer come through `onSource` when they open.
    this.#answered = new Set(assets.filter((a) => !this.#sources.has(a)));
    return ready;
  }

  /** Assets of the plan that were still opening when `setPlan` answered. */
  #answered = new Set<string>();

  ring(asset: string): PcmRing | undefined {
    return this.#sources.get(asset)?.ring;
  }

  /** The merged source spans wanted now, by asset and start. */
  cursors(): Array<{ asset: string; lo: number; hi: number }> {
    return this.#cursors.map((c) => ({ asset: c.asset, lo: c.lo, hi: c.hi }));
  }

  /** Moves the window to timeline second `t`: lays the rings' spans out (the filling is `pump`'s). */
  setPlayhead(t: number): void {
    const plan = this.#plan;
    if (plan === undefined) return;
    const w0 = t - this.#behind;
    const w1 = t + this.#ahead;
    const byAsset = new Map<string, Cursor[]>();
    for (const it of plan.items) {
      const s = this.#sources.get(it.asset);
      if (s === undefined) continue;
      const from = seconds(it.from);
      const to = seconds(it.to);
      const a = Math.max(from, w0);
      const b = Math.min(to, w1);
      if (b <= a) continue;
      const speed = seconds(it.speed);
      const src = seconds(it.sourceFrom);
      const reach = this.#margin * Math.max(1, speed);
      const total = s.ring.total;
      let lo = Math.max(0, Math.floor((src + (a - from) * speed - reach) * RATE));
      let hi = Math.ceil((src + (b - from) * speed + reach) * RATE);
      if (total >= 0) {
        hi = Math.min(hi, total);
        lo = Math.min(lo, hi);
      }
      if (hi <= lo) continue;
      const list = byAsset.get(it.asset) ?? [];
      list.push({ asset: it.asset, item: it.item, lo, hi, distance: Math.max(0, a - t, t - b) });
      byAsset.set(it.asset, list);
    }
    const all: Cursor[] = [];
    for (const [asset, list] of byAsset) {
      // Cursors whose spans overlap share one; past 16 spans the nearest are kept. Whether an
      // item goes silent is the mixer's to say (its cursors at one quantum, `cursorStalls`):
      // over a window of 8 s far more cursors can pass than are ever read at once.
      const merged = merge(list)
        .sort((x, y) => x.distance - y.distance)
        .slice(0, MAX_SPANS)
        .sort((x, y) => x.lo - y.lo);
      all.push(...merged);
      const s = this.#sources.get(asset)!;
      const { spans, changed } = s.ring.layout(merged);
      s.wanted = spans.map((span, i) => ({ span, want: merged[i]! }));
      if (changed) this.#o.onSpans?.(asset, s.ring.spans);
    }
    for (const [asset, s] of this.#sources) {
      if (byAsset.has(asset)) continue;
      s.ring.layout([]);
      s.wanted = [];
    }
    this.#cursors = all.sort((x, y) => (x.asset < y.asset ? -1 : x.asset > y.asset ? 1 : x.lo - y.lo));
    this.#playhead = t;
  }

  /** Fills every span up to its want; one pump at a time (a call during one runs it again after). */
  pump(): Promise<void> {
    if (this.#pumping !== undefined) {
      this.#again = true;
      return this.#pumping;
    }
    const run = async (): Promise<void> => {
      try {
        do {
          this.#again = false;
          await this.#fill(this.#abort.signal);
        } while (this.#again && !this.#abort.signal.aborted);
      } finally {
        this.#pumping = undefined;
      }
    };
    this.#pumping = run();
    return this.#pumping;
  }

  /** Round-robin over the spans, one block each, nearest the playhead first, until all are full. */
  async #fill(signal: AbortSignal): Promise<void> {
    for (;;) {
      let progressed = false;
      for (const [asset, s] of this.#sources) {
        for (const w of s.wanted) {
          if (signal.aborted) return;
          progressed = (await this.#step(asset, s, w, signal)) === "read" || progressed;
        }
      }
      if (!progressed) return;
    }
  }

  /**
   * One asset's spans, one block each in turn, until a pass finds every one full (or nothing
   * more can be read): bounded by its own window, whatever the playhead does meanwhile.
   */
  async #fillAsset(asset: string, signal: AbortSignal): Promise<void> {
    for (;;) {
      const s = this.#sources.get(asset);
      if (s === undefined) return;
      let full = true;
      let progressed = false;
      for (const w of s.wanted) {
        if (signal.aborted) return;
        const r = await this.#step(asset, s, w, signal);
        if (r !== "full") full = false;
        if (r === "read") progressed = true;
      }
      if (full || !progressed) return;
    }
  }

  /** One block into `w.span` towards its want: `full` when it holds it all, `read` when frames came, else `none`. */
  async #step(asset: string, s: Source, { span, want }: Source["wanted"][number], signal: AbortSignal): Promise<"full" | "read" | "none"> {
    // A span holding frames before its want keeps them (the window moved on); one that
    // starts after the want's start, or holds nothing of it, starts again there.
    if ((span.lo > want.lo || span.hi < want.lo) && !(span.lo === want.lo && span.hi === want.lo)) span.reset(want.lo);
    const end = s.reader.total >= 0 ? Math.min(want.hi, s.reader.total) : want.hi;
    const from = span.hi;
    if (from >= end) return "full";
    const to = Math.min(end, from + this.#block);
    let planes: Float32Array[];
    try {
      planes = await s.reader.read(from, to, signal);
    } catch (e) {
      if (!signal.aborted) this.#notice("PREVIEW_STALLED", `the audio of asset ${asset} could not be read`, { what: "audio", asset, reason: "read", millis: 0, cause: (e as Partial<FinErrorLike>).code ?? String(e) });
      return "none";
    }
    // The writes since the read began may have moved this span: append only where it still ends.
    if (span.hi !== from) return "none";
    const n = planes[0]?.length ?? 0;
    span.append(planes, n);
    if (n < to - from && s.ring.total < 0) s.ring.setTotal(from + n);
    else if (s.reader.total >= 0 && s.ring.total !== s.reader.total) s.ring.setTotal(s.reader.total);
    return n > 0 ? "read" : "none";
  }

  /** A notice, at most once a second for one asset, reason and cause (a failing read is retried every pump). */
  #notice(code: string, message: string, details: Record<string, unknown>): void {
    // The cause too: a source that is late and then fails to open says both.
    const key = `${code}\0${String(details.asset)}\0${String(details.reason)}\0${String(details.cause)}`;
    const now = Date.now();
    if (now - (this.#told.get(key) ?? -Infinity) < 1000) return;
    this.#told.set(key, now);
    this.#o.onNotice?.({ code, message, details });
  }

  /** Stops filling (reads in flight are aborted). */
  close(): void {
    this.#abort.abort();
    this.#abort = new AbortController();
  }
}

/** Cursors of one asset merged where their spans overlap or touch, by start. */
function merge(list: readonly Cursor[]): Cursor[] {
  const sorted = [...list].sort((a, b) => a.lo - b.lo);
  const out: Cursor[] = [];
  for (const c of sorted) {
    const last = out.at(-1);
    if (last !== undefined && c.lo <= last.hi) out[out.length - 1] = { ...last, hi: Math.max(last.hi, c.hi), distance: Math.min(last.distance, c.distance) };
    else out.push(c);
  }
  return out;
}

