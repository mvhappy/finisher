/**
 * The classes of an element that set its height, each with its variants (`h-8`,
 * `pointer-coarse:h-10`). For the rows that hold a control to the density's
 * size: a height has no role and no output a test without a browser can read.
 */
export function heightClasses(element: Element): string[] {
  return [...element.classList].filter((name) => /(^|:)h-/.test(name));
}
