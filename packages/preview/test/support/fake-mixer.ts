/**
 * A stand-in for the worklet `.wasm` (Task 7's `fin_mix_*` ABI) for the Node tests of the copy
 * loop: plain items at speed 1, no effects, gain 1. Each item is one read cursor; its wants are
 * the source frames its next quantum reads; a render sums each item's frames from whichever slot
 * holds them and counts every frame no slot holds as an underrun, as `window.rs` does. The real
 * mixer is exercised by the harness rows and `crates/fin-wasm/tests/node/a0.mjs`.
 */
import type { WorkletExports } from "../../src/audio/worklet.ts";

interface Item {
  item: string;
  source: number;
  cursor: number;
  from: number;
  to: number;
  sourceFrom: number;
}

interface Slot {
  ptr: number;
  at: number;
  frames: number;
}

const SLOT_FRAMES = 48_000;
const num = (r: string): number => {
  const [n, d] = r.split("/");
  return Number(n) / Number(d ?? 1);
};

/** `control.fail`: renders that fail (answer −3) from now on; `control.renders`: render calls; `control.errors`: error texts formatted. */
export function fakeMixer(): WorkletExports & { readonly windows: Array<[number, number, number, number]>; readonly control: { fail: number; renders: number; errors: number } } {
  const memory = new WebAssembly.Memory({ initial: 16, maximum: 4096 });
  let top = 1024;
  const alloc = (len: number): number => {
    const ptr = top;
    top += Math.ceil(len / 8) * 8;
    const need = Math.ceil(top / 65536) - memory.buffer.byteLength / 65536;
    if (need > 0) memory.grow(need);
    return ptr;
  };
  const text = (ptr: number, len: number) => new TextDecoder().decode(new Uint8Array(memory.buffer, ptr, len).slice());
  let items: Item[] = [];
  const sources = new Map<string, { id: number; channels: number; slots: Slot[] }>();
  let byId: { id: number; channels: number; slots: Slot[] }[] = [];
  let planned = false;
  let position = 0;
  const stats = { quanta: 0, underrunFrames: 0, underrunReads: 0 };
  const windows: Array<[number, number, number, number]> = [];
  const control = { fail: 0, renders: 0, errors: 0 };
  const active = () => items.filter((i) => i.from <= position && position < i.to && byId[i.source] !== undefined);

  return {
    memory,
    windows,
    control,
    fin_arena_alloc: alloc,
    fin_arena_reset: () => undefined,
    fin_mix_new(ptr, len) {
      const plan = JSON.parse(text(ptr, len)) as { from: string; items: { item: string; asset: string; from: string; to: string; sourceFrom: string }[] };
      position = Math.round(num(plan.from) * 48_000);
      const perAsset = new Map<string, number>();
      items = plan.items.map((i) => {
        const cursor = perAsset.get(i.asset) ?? 0;
        perAsset.set(i.asset, cursor + 1);
        return { item: i.item, source: -1, cursor, from: Math.round(num(i.from) * 48_000), to: Math.round(num(i.to) * 48_000), sourceFrom: Math.round(num(i.sourceFrom) * 48_000), asset: i.asset } as Item & { asset: string };
      });
      sources.clear();
      byId = [];
      stats.quanta = 0;
      stats.underrunFrames = 0;
      stats.underrunReads = 0;
      planned = true;
      return 0;
    },
    fin_mix_source(ptr, len, layout) {
      if (!planned) return -1;
      const asset = text(ptr, len);
      const id = byId.length;
      const s = { id, channels: layout, slots: Array.from({ length: 16 }, () => ({ ptr: alloc(layout * SLOT_FRAMES * 4), at: 0, frames: 0 })) };
      sources.set(asset, s);
      byId.push(s);
      for (const i of items as (Item & { asset: string })[]) if (i.asset === asset) i.source = id;
      return id;
    },
    fin_mix_wants_max: () => (planned ? Math.max(1, items.length) : -1),
    fin_mix_wants(out, cap) {
      const a = active();
      const w = new Int32Array(memory.buffer, out, 5 * cap);
      a.slice(0, cap).forEach((i, k) => {
        const at = i.sourceFrom + position - i.from;
        w.set([i.source, i.cursor, at % 2 ** 32 | 0, Math.floor(at / 2 ** 32), 128], 5 * k);
      });
      return Math.min(a.length, cap);
    },
    fin_mix_window(source, slot, lo, hi, frames) {
      const s = byId[source]?.slots[slot];
      if (s === undefined || frames > SLOT_FRAMES) return 0;
      s.at = hi * 2 ** 32 + (lo >>> 0);
      s.frames = frames;
      windows.push([source, slot, s.at, frames]);
      return s.ptr;
    },
    fin_mix_render(outL, outR, frames) {
      control.renders++;
      if (control.fail > 0) {
        control.fail--;
        return -3;
      }
      const l = new Float32Array(memory.buffer, outL, frames).fill(0);
      const r = new Float32Array(memory.buffer, outR, frames).fill(0);
      for (const i of active()) {
        const src = byId[i.source]!;
        let missing = 0;
        for (let f = 0; f < frames; f++) {
          const at = i.sourceFrom + position - i.from + f;
          const slot = src.slots.find((s) => s.frames > 0 && s.at <= at && at < s.at + s.frames);
          if (slot === undefined) {
            missing++;
            continue;
          }
          const d = new Float32Array(memory.buffer, slot.ptr, src.channels * slot.frames);
          l[f]! += d[at - slot.at]!;
          r[f]! += d[(src.channels - 1) * slot.frames + at - slot.at]!;
        }
        if (missing > 0) {
          stats.underrunFrames += missing;
          stats.underrunReads++;
        }
      }
      position += frames;
      stats.quanta++;
      return 0;
    },
    fin_mix_seek(lo, hi) {
      position = hi * 2 ** 32 + (lo >>> 0);
      return planned ? 0 : -1;
    },
    fin_mix_stats(out) {
      new Uint32Array(memory.buffer, out, 15).set([stats.quanta, 0, stats.underrunFrames, stats.underrunReads, 0, 0, 0, position % 2 ** 32, Math.floor(position / 2 ** 32), 0, 0, 0, 0, 0, 15]);
      return 15;
    },
    fin_mix_error(out, cap) {
      control.errors++;
      const text = new TextEncoder().encode("AUDIO_NON_FINITE: a test failure");
      new Uint8Array(memory.buffer, out, Math.min(cap, text.length)).set(text.subarray(0, cap));
      return text.length;
    },
  };
}
