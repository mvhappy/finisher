// The audio readers a mix opens of each asset (#224's memory preflight of `media.render` and
// `media.listen`), from the timeline as the snapshot gives it. A mix keeps a pool of decoders per
// asset (`fin-workers` `mix_sources.rs` `Pool::take`): an item takes, at its first read, an idle
// decoder whose last read is not past its source time, and opens another when every one is held
// or past it; the pool keeps them all until the block of the asset's last item ends, when the
// asset's sources and so its whole pool are dropped. Every decoder of an MP4/MOV asset, in every
// pool of the job, reads one audio table, parsed once (#788: `mix_sources.rs`' verdict share);
// another container's decoders each parse their own (`table-memory.ts` `SourceTables.shared`),
// and each decoder has its own state (`AUDIO_DECODER_BYTES`). The model counts
// every asset's pool at once, as if none were dropped before the mix ends (high where one
// asset's items all end before another's begin).
// An item's source is dropped, and its decoder freed, at the end of the block in which the item
// ends (`fin-audio` `Mixer::render`), and both mixes run in 1 s blocks from the range's start
// (`render_audio.rs` `block`, `listen.rs` `BLOCK`): so a cut forward to a later source time
// reuses a decoder freed by then, while overlapping clips, cuts back and a cut within the block
// another of the asset's items ends in each open one more. `poolSize` replays that over the
// items in timeline order. A render mixes its range twice, one pass after the other, each with
// its own pools; a listen keeps one mix of the whole range and one per outer track alive
// together (`listen.rs`), so an asset on two tracks has a pool in the mix and one in each track's
// pass.
//
// The items are what `fin_core::eval::eval_audio` mixes, approximately: clips on audio tracks and
// nested timelines on any track (a nested timeline's clips through its item's window, at most
// `NEST_DEPTH` deep), never a muted track, nor an unsoloed one while a track of its timeline is
// soloed; by their `start`, `duration`, `sourceIn` and `speed`. Not modelled, so the count can be
// low: a transition's crossfade (both sides read at once), pre-roll and fades past an item's
// bounds; and it can be high where a decoder's last read is taken as its item's last source time.
import { type Rat, rational } from "./look.ts";

/** How deep nested timelines are followed, as `eval_audio` does (`fin-core` `MAX_NESTING`); a cycle ends there too. */
const NEST_DEPTH = 16;

/** The mixes' block, in seconds. */
const BLOCK_S = 1;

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

/** A track as the snapshot gives it (the fields read here). */
interface TrackJson {
  readonly id?: string;
  readonly kind?: string;
  readonly mute?: boolean;
  readonly solo?: boolean;
  readonly items?: ReadonlyArray<unknown>;
}

/** A timeline as the snapshot gives it (the fields read here). */
export interface MixTimeline {
  readonly id: string;
  readonly tracks?: ReadonlyArray<TrackJson>;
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

const isNested = (raw: unknown): boolean => (raw as ItemJson | null)?.kind === "nested";

/** The tracks of `t` that sound (`eval_audio`'s rule): audio tracks and tracks with a nested timeline, unmuted, soloed when any is. */
function soundingTracks(t: MixTimeline): TrackJson[] {
  const sounds = (k: TrackJson) => k.kind === "audio" || (k.items ?? []).some(isNested);
  const all = (t.tracks ?? []).filter(sounds);
  const solo = all.some((k) => k.solo === true);
  return all.filter((k) => k.mute !== true && (!solo || k.solo === true));
}

/**
 * The clips timeline `tl` (and the nested timelines it uses) mixes within `from` to `to`
 * (seconds), clipped to it, each under its outer track.
 */
export function mixItems(timelines: ReadonlyArray<MixTimeline>, tl: MixTimeline, from: number, to: number): MixItem[] {
  const out: MixItem[] = [];
  // `t`'s items seen through the window `[lo, hi)` of its own time, placed at `at` + (time − lo).
  const walk = (t: MixTimeline, lo: number, hi: number, at: number, outer: string | undefined, depth: number): void => {
    for (const track of soundingTracks(t)) {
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
        if (item.kind === "clip" && track.kind === "audio" && typeof item.asset === "string") {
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

/**
 * The decoders one asset's pool opens over `items` (its items in one mix of a range from
 * `from`), as `Pool::take` does: a decoder is free once the block its item ended in is done.
 */
export function poolSize(items: ReadonlyArray<MixItem>, from = 0): number {
  const EPS = 1e-9;
  const blockStart = (t: number) => from + Math.floor((t - from) / BLOCK_S + EPS) * BLOCK_S;
  const blockEnd = (t: number) => from + Math.ceil((t - from) / BLOCK_S - EPS) * BLOCK_S;
  const order = [...items].sort((x, y) => x.start - y.start || x.sourceIn - y.sourceIn);
  const decoders: Array<{ pos: number; free: number }> = [];
  for (const it of order) {
    const taken = blockStart(it.start);
    let best: { pos: number; free: number } | undefined;
    for (const d of decoders) if (d.free <= taken + EPS && d.pos <= it.sourceIn + EPS && (best === undefined || d.pos > best.pos)) best = d;
    const d = best ?? { pos: 0, free: 0 };
    if (best === undefined) decoders.push(d);
    d.pos = it.sourceOut;
    d.free = blockEnd(it.end);
  }
  return decoders.length;
}

const byAsset = (items: ReadonlyArray<MixItem>): Map<string, MixItem[]> => {
  const m = new Map<string, MixItem[]>();
  for (const it of items) m.set(it.asset, [...(m.get(it.asset) ?? []), it]);
  return m;
};

/** A render's audio readers of each asset: one pass's pool (its two passes run one after the other). */
export function renderReaders(items: ReadonlyArray<MixItem>, from = 0): Map<string, number> {
  return new Map([...byAsset(items)].map(([asset, its]) => [asset, poolSize(its, from)]));
}

/** A listen's audio readers of each asset: its pool in the whole mix plus its pool in each outer track's pass. */
export function listenReaders(items: ReadonlyArray<MixItem>, from = 0): Map<string, number> {
  return new Map(
    [...byAsset(items)].map(([asset, its]) => {
      const tracks = new Set(its.map((i) => i.track));
      const perTrack = [...tracks].reduce((sum, t) => sum + poolSize(its.filter((i) => i.track === t), from), 0);
      return [asset, poolSize(its, from) + perTrack];
    }),
  );
}
