// The one rule of the bundle's prompt names (fc §4.4 step 5): no two prompts that come with the
// app share a local name. No imports and no runtime-only syntax, so `scripts/bundle-native-plugins.mjs`
// loads this file too (Node strips the types): packaging and the server's start apply one check.

/** A prompt that comes with the app: its local `name` and its qualified `id`. */
export interface BundleName {
  readonly name: string;
  readonly id: string;
}

/** The first local name defined more than once, with every id that defines it; none when the names are unique. */
export function duplicateBundleName(entries: Iterable<BundleName>): { readonly name: string; readonly ids: readonly string[] } | undefined {
  const seen = new Map<string, string[]>();
  for (const e of entries) seen.set(e.name, [...(seen.get(e.name) ?? []), e.id]);
  for (const [name, ids] of seen) if (ids.length > 1) return { name, ids };
  return undefined;
}
