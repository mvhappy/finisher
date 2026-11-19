// Device-tagged ids (spec 4 §4.9.1) for tests that name minted ids: every id the store mints
// is `<prefix><n>_<tag>`, the tag random per (project, server); genesis ids (`t1`, `t2`, `tl1`)
// stay bare. A test learns the tag from the first id a commit's bindings give it and spells the
// rest with it.
import { expect } from "vitest";

/** Four lower-case Crockford base-32 characters (no `i`, `l`, `o`, `u`). */
const TAG = "[0-9a-hjkmnp-tv-z]{4}";

/** The device tag of a minted id (`a1_7kq3` → `7kq3`). Throws on a bare id. */
export function tagOf(id: unknown): string {
  const m = typeof id === "string" ? new RegExp(`^[a-z-]+\\d+_(${TAG})$`).exec(id) : null;
  if (m === null) throw new Error(`${JSON.stringify(id)} carries no device tag`);
  return m[1]!;
}

/** A matcher for `base` minted under some device tag: `minted("a1")` matches `a1_7kq3`. */
export function minted(base: string): unknown {
  return expect.stringMatching(new RegExp(`^${base}_${TAG}$`));
}

/** A project's device tag, read from an id it minted. */
export class Tag {
  readonly tag: string;

  constructor(tag: string) {
    this.tag = tag;
  }

  static of(id: unknown): Tag {
    return new Tag(tagOf(id));
  }

  /** `base` (`c1`, `try-1`) under this tag: `c1_7kq3`. */
  id(base: string): string {
    return `${base}_${this.tag}`;
  }

  /**
   * `value` with every whole-word occurrence of each of `bases` tagged, in every string and
   * object key. A word is a run of `[A-Za-z0-9_-]`, so `a1` in `a1_7kq3` or `ta1` is left.
   */
  json<T>(value: T, bases: readonly string[]): T {
    if (typeof value === "string") return this.text(value, bases) as T;
    if (Array.isArray(value)) return value.map((v) => this.json(v, bases)) as T;
    if (value !== null && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [this.text(k, bases), this.json(v, bases)])) as T;
    }
    return value;
  }

  /** `text` with every whole-word occurrence of each of `bases` tagged (see `json`). */
  text(text: string, bases: readonly string[]): string {
    return text.replace(/[A-Za-z0-9_-]+/g, (w) => (bases.includes(w) ? this.id(w) : w));
  }
}
