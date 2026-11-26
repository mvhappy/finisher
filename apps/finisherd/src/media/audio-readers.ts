// The audio readers a mix opens of each asset (#224's memory preflight of `media.render` and
// `media.listen`), from the timeline as the snapshot gives it. A mix keeps a pool of decoders per
// asset (`fin-workers` `mix_sources.rs` `Pool::take`): an item takes, at its first read, an idle
// decoder not past its source time, opens another when every one is held or past it, and none
// is dropped before the mix ends. So cuts of one source at increasing times walk one decoder
// forward, while overlapping clips of it and cuts back to an earlier time each add one; each
// decoder holds the asset's audio table. `poolSize` replays that over the items in timeline
// order. A render mixes its range twice, one pass after the other, each with its own pools; a
// listen keeps one mix of the whole range and one per outer track alive together (`listen.rs`),
// so an asset on two tracks has a pool in the mix and one in each track's pass.
//
// An approximation of the worker's own plan (`fin_core::eval::eval_audio`): clips by their
// `start`, `duration`, `sourceIn` and `speed`, a nested timeline's clips through its item's
// window, at most `NEST_DEPTH` deep; it errs high (a decoder is taken as past its item's last
// source time, and an asset a listen reads from its `pcm48` entry is counted as decoded).
import { type Rat, rational } from "./look.ts";

/** How deep nested timelines are followed (a cycle ends there too). */
const NEST_DEPTH = 8;

interface ItemJson {
  readonly id?: string;
  readonly kind?: string;
  readonly asset?: unknown;
  readonly timeline?: unknown;
  readonly start?: unknown;
  readonly duration?: unknown;
  readonly sourceIn?: unknown;
  readonly speed?: unknown;
}

/** A timeline as the snapshot gives it (the fields read here). */
export interface MixTimeline {
  readonly id: string;
  readonly tracks?: ReadonlyArray<{ readonly id?: string; readonly items?: ReadonlyArray<unknown> }>;
}

/** One clip's audio in a mix: its asset, outer track, timeline time and source time, in seconds. */
export interface MixItem {
  readonly asset: string;
  readonly track: string;
  readonly start: number;
  readonly end: number;
  readonly sourceIn: number;
  readonly sourceOut: number;
}

const num = (r: Rat): number => Number(r.n) / Number(r.d);

const secs = (v: unknown): number | undefined => {
  const r = typeof v === "string" ? rational(v) : undefined;
  return r === undefined ? undefined : num(r);
};

/**
 * The clips of timeline `tl` (and of the nested timelines it uses) that play within `from` to
 * `to` (seconds), clipped to it, each under its outer track.
 */
export function mixItems(timelines: ReadonlyArray<MixTimeline>, tl: MixTimeline, from: number, to: number): MixItem[] {
  const out: MixItem[] = [];
  // `t`'s items seen through the window `[lo, hi)` of its own time, placed at `at` + (time − lo).
  const walk = (t: MixTimeline, lo: number, hi: number, at: number, outer: string | undefined, depth: number): void => {
    for (const track of t.tracks ?? []) {
      const trackId = outer ?? track.id ?? "";
      for (const raw of track.items ?? []) {
        const item = raw as ItemJson;
        const start = secs(item.start);
        const duration = secs(item.duration);
        if (start === undefined || duration === undefined || duration <= 0) continue;
        const a = Math.max(start, lo);
        const b = Math.min(start + duration, hi);
        if (b <= a) continue;
        const speed = Math.abs(secs(item.speed) ?? 1) || 1;
        const sourceIn = (secs(item.sourceIn) ?? 0) + (a - start) * speed;
        if (item.kind === "clip" && typeof item.asset === "string") {
          out.push({ asset: item.asset, track: trackId, start: at + (a - lo), end: at + (b - lo), sourceIn, sourceOut: sourceIn + (b - a) * speed });
        } else if (item.kind === "nested" && depth < NEST_DEPTH) {
          const nested = timelines.find((x) => x.id === item.timeline);
          if (nested !== undefined) walk(nested, sourceIn, sourceIn + (b - a) * speed, at + (a - lo), trackId, depth + 1);
        }
      }
    }
  };
  walk(tl, from, to, from, undefined, 0);
  return out;
}

/** The decoders one asset's pool opens over `items` (its items in one mix), as `Pool::take` does. */
export function poolSize(items: ReadonlyArray<MixItem>): number {
  const order = [...items].sort((x, y) => x.start - y.start || x.sourceIn - y.sourceIn);
  const decoders: Array<{ pos: number; free: number }> = [];
  for (const it of order) {
    let best: { pos: number; free: number } | undefined;
    for (const d of decoders) if (d.free <= it.start && d.pos <= it.sourceIn && (best === undefined || d.pos > best.pos)) best = d;
    const d = best ?? { pos: 0, free: 0 };
    if (best === undefined) decoders.push(d);
    d.pos = it.sourceOut;
    d.free = it.end;
  }
  return decoders.length;
}

const byAsset = (items: ReadonlyArray<MixItem>): Map<string, MixItem[]> => {
  const m = new Map<string, MixItem[]>();
  for (const it of items) m.set(it.asset, [...(m.get(it.asset) ?? []), it]);
  return m;
};

/** A render's audio readers of each asset: one pass's pool (its two passes run one after the other). */
export function renderReaders(items: ReadonlyArray<MixItem>): Map<string, number> {
  return new Map([...byAsset(items)].map(([asset, its]) => [asset, poolSize(its)]));
}

/** A listen's audio readers of each asset: its pool in the whole mix plus its pool in each outer track's pass. */
export function listenReaders(items: ReadonlyArray<MixItem>): Map<string, number> {
  return new Map(
    [...byAsset(items)].map(([asset, its]) => {
      const tracks = new Set(its.map((i) => i.track));
      const perTrack = [...tracks].reduce((sum, t) => sum + poolSize(its.filter((i) => i.track === t)), 0);
      return [asset, poolSize(its) + perTrack];
    }),
  );
}
