// The bounds on a worker's item reports (spec §6.4; readiness audit CTRL-J4). A worker, or a
// plugin speaking the envelope, must not grow `control.db` or the engine's memory without
// limit: a batch kind's items must be in the job's batch (`itemUnknown`); a job records at most
// `MAX_JOB_ITEMS` items (a batch kind's batch bounds its own) and `MAX_JOB_ITEM_BYTES` of
// outcomes, each at most `MAX_ITEM_BYTES` (`itemLimit`, `itemTooLarge`); an item acknowledged
// again in the same attempt is dropped. Each refusal is a protocol error of the attempt.

/** The longest item name a worker may report (a longer one is a protocol error). */
export const MAX_ITEM_CHARS = 1024;
/** The most items a job of a kind without a batch records, over all its attempts. */
export const MAX_JOB_ITEMS = 4096;
/** The largest outcome (its value's or its error's JSON, in bytes) one item may record. */
export const MAX_ITEM_BYTES = 64 * 1024;
/** The most outcome bytes a job records over all its items and attempts. */
export const MAX_JOB_ITEM_BYTES = 16 * 1024 * 1024;

export interface ItemRefusal {
  readonly message: string;
  readonly details: Readonly<Record<string, unknown>>;
}

/** The size of an outcome as stored: its value's or its error's JSON, in UTF-8 bytes. */
export function outcomeBytes(value: unknown, error: unknown): number {
  const v = error ?? value;
  return v === undefined ? 0 : Buffer.byteLength(JSON.stringify(v) ?? "", "utf8");
}

const quote = (item: string): string => JSON.stringify(item.length > 64 ? `${item.slice(0, 64)}…` : item);

export class ItemGate {
  readonly #batch: ReadonlySet<string> | undefined;
  /** Every item the job recorded (earlier attempts' from the store) with its outcome's bytes. */
  readonly #sizes: Map<string, number>;
  readonly #acked = new Set<string>();
  #bytes = 0;

  /** `batch`: the job's batch (a batch kind's `items(params)`); `stored`: its recorded items' sizes. */
  constructor(batch: ReadonlyArray<string> | undefined, stored: ReadonlyMap<string, number>) {
    this.#batch = batch === undefined ? undefined : new Set(batch);
    this.#sizes = new Map(stored);
    for (const n of stored.values()) this.#bytes += n;
  }

  #name(item: string): ItemRefusal | undefined {
    if (item.length > MAX_ITEM_CHARS) {
      return { message: `the worker reported an item name of ${item.length} characters`, details: { protocol: "itemTooLong", limit: MAX_ITEM_CHARS } };
    }
    if (this.#batch !== undefined && !this.#batch.has(item)) {
      return { message: `the worker reported item ${quote(item)}, which is not in the job's batch`, details: { protocol: "itemUnknown", item } };
    }
    return undefined;
  }

  /** A `begin`: its name, and (without a batch) at most `MAX_JOB_ITEMS` items in flight. */
  begin(item: string, inFlight: ReadonlySet<string>): ItemRefusal | undefined {
    const bad = this.#name(item);
    if (bad !== undefined) return bad;
    if (this.#batch === undefined && inFlight.size >= MAX_JOB_ITEMS && !inFlight.has(item)) {
      return { message: `the worker began more than ${MAX_JOB_ITEMS} items at once`, details: { protocol: "itemLimit", limit: MAX_JOB_ITEMS } };
    }
    return undefined;
  }

  /**
   * An outcome of `bytes` for `item`: `"take"` (now counted), `"repeat"` (acknowledged before in
   * this attempt: dropped), or why it is refused.
   */
  ack(item: string, bytes: number): "take" | "repeat" | ItemRefusal {
    const bad = this.#name(item);
    if (bad !== undefined) return bad;
    if (this.#acked.has(item)) return "repeat";
    if (bytes > MAX_ITEM_BYTES) {
      return { message: `the worker reported an outcome of ${bytes} bytes for item ${quote(item)}`, details: { protocol: "itemTooLarge", scope: "item", limit: MAX_ITEM_BYTES, bytes } };
    }
    const old = this.#sizes.get(item);
    if (old === undefined && this.#batch === undefined && this.#sizes.size >= MAX_JOB_ITEMS) {
      return { message: `the worker reported more than ${MAX_JOB_ITEMS} items for the job`, details: { protocol: "itemLimit", limit: MAX_JOB_ITEMS } };
    }
    const total = this.#bytes - (old ?? 0) + bytes;
    if (total > MAX_JOB_ITEM_BYTES) {
      return { message: `the job's item outcomes would pass ${MAX_JOB_ITEM_BYTES} bytes`, details: { protocol: "itemTooLarge", scope: "job", limit: MAX_JOB_ITEM_BYTES } };
    }
    this.#acked.add(item);
    this.#sizes.set(item, bytes);
    this.#bytes = total;
    return "take";
  }
}
