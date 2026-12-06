/**
 * The classes of an element that set its height, its least and its greatest
 * too, each with its variants (`h-8`, `min-h-8`, `pointer-coarse:h-10`). For
 * the rows that hold a control to the density's size: a height has no role and
 * no output a test without a browser can read.
 */
export function heightClasses(element: Element): string[] {
  return [...element.classList].filter((name) => /(^|:)(min-|max-)?h-/.test(name));
}
