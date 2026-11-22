// Device-tagged ids (spec 4 §4.9.1): every id the store mints carries the tag of the (project,
// server) that minted it, `a1_7kq3`, random per run; only genesis ids (`t1`, `t2`, `tl1`, `main`)
// stay bare. The scenarios learn the tag from a write's JSON output and name later ids with it,
// so their checks still pin each id's number.

/** The tag alphabet: lower-case Crockford base 32 (no i, l, o, u). */
const TAG = "[0-9a-hjkmnp-tv-z]{4}";
/**
 * A tagged id (a prefix, a number, `_` and a tag) or a default branch name (`try-<n>_<tag>`).
 * Global: use with `matchAll` or `replace`.
 */
export const TAGGED_ID = new RegExp(`\\b([a-z]+[0-9]+|try-[0-9]+)_(${TAG})\\b`, "g");
/** Stands for a run's device tag in normalised text and goldens. */
export const TAG_PLACEHOLDER = "<tag>";

/** Every tagged id in `value` (any JSON or string), in order of appearance. */
export function taggedIds(value) {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  return [...text.matchAll(TAGGED_ID)].map((m) => m[0]);
}

/**
 * The device tag of the ids in `value` (a write's output, a `fin status`, a view): throws when it
 * holds none or more than one tag, so a scenario never guesses.
 */
export function tagOf(value) {
  const tags = new Set(taggedIds(value).map((id) => id.slice(id.lastIndexOf("_") + 1)));
  if (tags.size !== 1) throw new Error(`expected one device tag in ${JSON.stringify(value).slice(0, 400)}, found ${JSON.stringify([...tags])}`);
  return [...tags][0];
}

/** `id` with `tag` (an id that already carries a tag is returned unchanged). */
export const withTag = (id, tag) => (new RegExp(`_${TAG}$`).test(id) ? id : `${id}_${tag}`);

/** A namer for one device's ids: `const id = tagged(tagOf(out)); id("c3") === "c3_7kq3"`. */
export const tagged = (tag) => (id) => withTag(id, tag);

/** `value` with every device tag replaced by `<tag>` (a string in, a string out; JSON otherwise). */
export function untag(value) {
  if (typeof value === "string") return value.replace(TAGGED_ID, `$1_${TAG_PLACEHOLDER}`);
  return JSON.parse(JSON.stringify(value).replace(TAGGED_ID, `$1_${TAG_PLACEHOLDER}`));
}

/** The ids a write's `diff` added, of `kind` when given (`asset`, `clip`, `track`, …), in order. */
export function addedIds(result, kind) {
  const changes = result?.diff?.changes ?? [];
  return changes.filter((c) => c.change === "added" && (kind === undefined || c.kind === kind)).map((c) => c.id);
}
