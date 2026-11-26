/**
 * `PresentationProbe` (6F Decision 15, arch §27.2 S3b): how long after rAF a frame reaches the
 * compositor's presentation. "The probe is a 1-px `elementtiming` element inserted every 30 rAFs";
 * the scheduler uses "the running median (last 9 probes) of Element Timing `presentationTime − rAF`".
 *
 * The bookkeeping is pure (`PresentationProbe`, fed rAF timestamps and presentation times); the DOM
 * side (`attachElementTimingProbe`) takes its `document` and `PerformanceObserver` injected.
 */

/** §27.2: a probe every 30 rAFs. */
export const PROBE_EVERY_RAFS = 30;
/** §27.2: the running median of the last 9 probes. */
export const PROBE_WINDOW = 9;
/** Probes still waiting for their presentation entry; older ones are dropped (never painted). */
const MAX_PENDING = 4;

export class PresentationProbe {
  #rafs = 0;
  #nextId = 0;
  readonly #pending = new Map<number, number>(); // id → the rAF timestamp it was inserted at
  readonly #samples: number[] = [];
  #unusable = 0;

  /**
   * Called once per rAF with its timestamp. Returns a probe id to insert with this frame (the
   * first rAF, then every 30th: §27.2), else null.
   */
  onRaf(rafTs: number): number | null {
    const due = this.#rafs % PROBE_EVERY_RAFS === 0;
    this.#rafs += 1;
    if (!due) return null;
    const id = this.#nextId++;
    this.#pending.set(id, rafTs);
    if (this.#pending.size > MAX_PENDING) this.#pending.delete(this.#pending.keys().next().value!);
    return id;
  }

  /** A probe's Element Timing `presentationTime`; unknown or repeated ids are ignored. */
  presented(id: number, presentationTime: number): void {
    const raf = this.#pending.get(id);
    if (raf === undefined) return;
    this.#pending.delete(id);
    this.#samples.push(presentationTime - raf);
    if (this.#samples.length > PROBE_WINDOW) this.#samples.shift();
  }

  /** The median of the last 9 `presentationTime − rAF`, ms; undefined before the first probe lands. */
  medianMs(): number | undefined {
    if (this.#samples.length === 0) return undefined;
    const s = [...this.#samples].sort((a, b) => a - b);
    const m = s.length >> 1;
    return s.length % 2 === 1 ? s[m]! : (s[m - 1]! + s[m]!) / 2;
  }

  /**
   * A probe whose entry has no `presentationTime`: dropped and counted, never replaced by
   * `renderTime`, because §27.2's per-platform offsets were measured against `presentationTime`.
   */
  unusable(id: number): void {
    if (this.#pending.delete(id)) this.#unusable += 1;
  }

  /** Probes dropped for want of `presentationTime`. */
  get unusableCount(): number {
    return this.#unusable;
  }

  /** The number of samples in the window. */
  get count(): number {
    return this.#samples.length;
  }

  /** Forgets the rAF count (the next rAF probes again) but keeps the measured pipeline depth. */
  restart(): void {
    this.#rafs = 0;
  }
}

/** The `PerformanceElementTiming` fields read here; only `presentationTime` counts (§27.2). */
interface ElementTimingEntry {
  identifier?: string;
  presentationTime?: number;
}

interface ProbeDocument {
  createElement(tag: "span"): {
    setAttribute(k: string, v: string): void;
    style: Partial<Record<string, string>>;
    textContent: string | null;
    remove(): void;
  };
  body: { append(el: unknown): void };
}

type ObserverCtor = new (cb: (list: { getEntries(): unknown[] }) => void) => {
  observe(o: { type: string; buffered?: boolean }): void;
  disconnect(): void;
};

const PREFIX = "fin-probe-";

/**
 * The DOM half: `insert(id)` adds a 1-px text element with `elementtiming="fin-probe-<id>"` (Element
 * Timing reports text and images only, and only a first paint, so each probe is a new element);
 * its entry calls `onPresented(id, presentationTime)` (or `onUnusable(id)` when the entry has no
 * `presentationTime`) and removes the element.
 */
export function attachElementTimingProbe(o: {
  document: ProbeDocument;
  PerformanceObserver: ObserverCtor;
  onPresented: (id: number, presentationTime: number) => void;
  onUnusable?: (id: number) => void;
}): { insert(id: number): void; close(): void } {
  const live = new Map<number, ReturnType<ProbeDocument["createElement"]>>();
  const observer = new o.PerformanceObserver((list) => {
    for (const raw of list.getEntries()) {
      const e = raw as ElementTimingEntry;
      if (!e.identifier?.startsWith(PREFIX)) continue;
      const id = Number(e.identifier.slice(PREFIX.length));
      const t = e.presentationTime;
      const el = live.get(id);
      if (el === undefined) continue;
      live.delete(id);
      el.remove();
      if (t !== undefined && t > 0) o.onPresented(id, t);
      else o.onUnusable?.(id);
    }
  });
  observer.observe({ type: "element", buffered: false });
  return {
    insert(id) {
      const el = o.document.createElement("span");
      el.setAttribute("elementtiming", `${PREFIX}${id}`);
      Object.assign(el.style, {
        position: "fixed",
        left: "0",
        top: "0",
        width: "1px",
        height: "1px",
        overflow: "hidden",
        fontSize: "1px",
        lineHeight: "1px",
        pointerEvents: "none",
      });
      el.textContent = ".";
      o.document.body.append(el);
      live.set(id, el);
      for (const [old, oldEl] of live) {
        if (live.size <= MAX_PENDING) break;
        oldEl.remove();
        live.delete(old);
      }
    },
    close() {
      observer.disconnect();
      for (const el of live.values()) el.remove();
      live.clear();
    },
  };
}
