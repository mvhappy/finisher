// The pure value resolver (8I Task 5; plugins-first-class §4.2, §4.3, §4.8), as far as 8K Task 4's
// `ui.theme` and `ui.layout` consumer needs it: class V over the value layers. The strongest layer
// that sets a key wins, key by key, in the order `kernel < bundled < plugin < server < user <
// folder < project < local` (owner answers 3, 13); `managed` locks over all of them.
//
// - `kernel` is the key table's default. `bundled` and `plugin` hold no kernel values of their own:
//   a pack reaches a kernel key only through a profile (8I Tasks 5 and 13, not here).
// - `folder` is reserved: in the order, never read.
// - `project` is the project file's values while it is trusted (`snapshot.project.trusted`, Task 8),
//   read only for a request that names a project; a key the table does not mark
//   `projectSettable` is listed `ignored` (`notProjectSettable`) and never applies.
// - A key the table does not know is listed `ignored` (`unknownKey`) in whatever layer holds it.
// - A non-human caller sees only agent-visible keys, with provenance reduced to `layer`.

import { CAPABILITY_PATTERN } from "@finisher/contracts/customise-keys";
import type { KernelKey } from "@finisher/core-types";
import type { CustomiseLayer, Ignored, Overridden, Resolved, ResolveAsk, ResolvedValues, Snapshot } from "./types.ts";

const PROVIDER_PREFIX = "defaults.provider.";

/** The key table's row for `key`: its own row, or the `defaults.provider.<capability>` row for a capability key. */
function rowOf(kernel: ReadonlyArray<KernelKey>, key: string): KernelKey | undefined {
  const own = kernel.find((row) => row.param === undefined && row.name === key);
  if (own !== undefined) return own;
  if (!key.startsWith(PROVIDER_PREFIX) || !CAPABILITY_PATTERN.test(key.slice(PROVIDER_PREFIX.length))) return undefined;
  return kernel.find((row) => row.param !== undefined && row.name.startsWith(PROVIDER_PREFIX));
}

/** The value layers that hold kernel values, weakest first (above `kernel`; `folder` never read). */
function layersOf(snapshot: Snapshot, ask: ResolveAsk): ReadonlyArray<readonly [CustomiseLayer, Readonly<Record<string, unknown>>]> {
  const project = ask.projectId === undefined ? undefined : (snapshot.project?.trusted ?? undefined);
  return [
    ["server", snapshot.server.values ?? {}],
    ["user", snapshot.user.values ?? {}],
    ["project", project?.values ?? {}],
    ["local", snapshot.local?.values ?? {}],
  ];
}

/** Resolves the kernel keys `ask` names (all when none) over `snapshot`'s layers. */
export function resolveValues(snapshot: Snapshot, ask: ResolveAsk): ResolvedValues {
  // person-check: visibility, not authority: a non-human caller sees agent-visible keys and only `layer` (§4.8); presence gates writes, not reads
  const person = ask.principal.human;
  const ignored: Ignored[] = [];
  /** Each key's values by layer, weakest first. */
  const said = new Map<string, Overridden[]>();
  for (const [layer, values] of layersOf(snapshot, ask)) {
    for (const [key, value] of Object.entries(values)) {
      const row = rowOf(snapshot.kernel, key);
      if (row === undefined) ignored.push({ layer, key, reason: "unknownKey" });
      else if (layer === "project" && !row.projectSettable) ignored.push({ layer, key, reason: "notProjectSettable" });
      else said.set(key, [...(said.get(key) ?? []), { layer, value }]);
    }
  }
  const locks = new Map<string, unknown>();
  for (const [key, value] of Object.entries(snapshot.managed.values ?? {})) {
    if (rowOf(snapshot.kernel, key) === undefined) ignored.push({ layer: "managed", key, reason: "unknownKey" });
    else locks.set(key, value);
  }

  const keys = ask.keys ?? [...new Set([...snapshot.kernel.filter((row) => row.param === undefined).map((row) => row.name), ...said.keys(), ...locks.keys()])];
  const values: Record<string, Resolved> = {};
  for (const key of keys) {
    const row = rowOf(snapshot.kernel, key);
    if (row === undefined || (!person && !row.agentVisible)) continue;
    // A parameterised row has no default of its own: a capability key nobody set is absent.
    const chain: Overridden[] = row.param === undefined ? [{ layer: "kernel", value: structuredClone(row.default) }] : [];
    chain.push(...(said.get(key) ?? []));
    const strongestFirst = chain.reverse();
    let resolved: Resolved;
    if (locks.has(key)) resolved = { value: locks.get(key), layer: "managed", locked: true, overrides: strongestFirst };
    else {
      const [winner, ...overrides] = strongestFirst;
      if (winner === undefined) continue;
      resolved = { value: winner.value, layer: winner.layer, overrides };
    }
    values[key] = person ? resolved : { value: resolved.value, layer: resolved.layer };
  }
  const visible = person ? ignored : ignored.filter((entry) => rowOf(snapshot.kernel, entry.key)?.agentVisible === true);
  return { values, ignored: visible };
}
