// The one measure of an inline value's size (sub-project 9 Task 46, plan decision P6), in a module
// that imports nothing: the server's check calls it (`customise.ts` re-exports it) and the page
// calls it before it sends, so the two cannot count differently. The page may load nothing that
// reaches `effect`; `cold-import.test.ts` holds this module's import graph empty.

/**
 * The size of an inline value (a personal key's, such as `ui.arrangements`) as its row's
 * `maxBytes` counts it: the UTF-8 bytes of the value as JSON indented by two spaces, which is
 * `JSON.stringify(value, null, 2)` and the form the `user` layer's file holds it in. Never the
 * compact JSON: `{list: [1, 1, ...]}` with 6000 items is 12 KiB compact and 42 KiB by this
 * measure. A value that cannot be written as JSON is over every cap.
 */
export function inlineValueBytes(value: unknown): number {
  try {
    return new TextEncoder().encode(JSON.stringify(value, null, 2) ?? "").length;
  } catch {
    return Number.MAX_SAFE_INTEGER;
  }
}
