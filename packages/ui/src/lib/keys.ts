/**
 * Where Home and End send focus in a row of `count` items: its first or its
 * last index. Any other key, or an empty row, gives undefined.
 */
export function edgeIndex(key: string, count: number): number | undefined {
  if (count <= 0) return undefined;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return undefined;
}
