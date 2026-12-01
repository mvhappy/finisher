// The pure value resolver (8I Task 5; plugins-first-class §4.2, §4.3, §4.7, §4.8). Class V: the
// strongest layer that sets a key wins, key by key, in the order `kernel < bundled < plugin <
// server < user < folder < project < local` (owner answer 3, 13); `managed` locks over all of
// them. Inside a layer a value set outside a profile beats that layer's profiles, and a later
// `profiles.active` entry beats an earlier one. `folder` is reserved: never read.
//
// Where a profile applies: a pack's at `plugin`, `@local/server`'s and `@local/user`'s at their
// own layer, the one a trusted project file names at `project` with its project-settable entries
// only. A profile whose pin no longer matches (`current: false`, Task 13) does not apply.
//
// A plugin's own `settings` key (`@publisher/name:key`, §3.12) resolves from its default (at
// `bundled` or `plugin`) through the layers its `scope` lists (`server`, `user`, `project`;
// `local` with `project`); a pack's profile never sets one (validation refuses a pack's own,
// and another plugin's is not its to set).

import { CAPABILITY_PATTERN } from "@finisher/contracts/customise-keys";
import type { CustomiseDoc, KernelKey, ProfileContribution, SettingContribution } from "@finisher/core-types";
import type { CustomiseLayer, Ignored, Overridden, Resolved, ResolveAsk, ResolvedValues, Snapshot } from "./types.ts";

/** The value layers, weakest first (`folder` is in the order and never read). */
const ORDER: ReadonlyArray<CustomiseLayer> = ["kernel", "bundled", "plugin", "server", "user", "folder", "project", "local"];

/** One layer's say on a key: the explicit value, or the profile that set it. */
interface Candidate {
  readonly layer: CustomiseLayer;
  readonly value: unknown;
  readonly profile?: string;
}

/** A profile that applies, where, and its entries. */
interface Applied {
  readonly id: string;
  readonly layer: CustomiseLayer;
  /** The pack it comes from, when a pack's (its values may not set plugin keys). */
  readonly pack: boolean;
  readonly values: Readonly<Record<string, unknown>>;
}

/** A key the resolver knows: a kernel row, or one plugin's own setting. */
type KeySpec =
  | { readonly kind: "kernel"; readonly row: KernelKey }
  | { readonly kind: "setting"; readonly plugin: string; readonly setting: SettingContribution; readonly home: CustomiseLayer };

const PROVIDER_PREFIX = "defaults.provider.";

const kernelCache = new WeakMap<ReadonlyArray<KernelKey>, { human: Readonly<Record<string, Resolved>>; agent: Readonly<Record<string, Resolved>> }>();

/**
 * The kernel defaults of `table` as resolved values (the fast path: with no customisation at all
 * a lookup is this map). Computed once per table; frozen.
 */
export function KERNEL_VALUES(table: ReadonlyArray<KernelKey>, human: boolean): Readonly<Record<string, Resolved>> {
  let cached = kernelCache.get(table);
  if (cached === undefined) {
    const build = (forHuman: boolean) => {
      const out: Record<string, Resolved> = {};
      for (const row of table) {
        if (row.param !== undefined || (!forHuman && !row.agentVisible)) continue;
        out[row.name] = Object.freeze(forHuman ? { value: row.default, layer: "kernel" as const, overrides: [] } : { value: row.default, layer: "kernel" as const });
      }
      return Object.freeze(out);
    };
    cached = { human: build(true), agent: build(false) };
    kernelCache.set(table, cached);
  }
  return human ? cached.human : cached.agent;
}

const EMPTY: ReadonlyArray<Ignored> = Object.freeze([]);

function docEmpty(d: CustomiseDoc | undefined): boolean {
  return d === undefined || (Object.keys(d.values ?? {}).length === 0 && (d.profiles?.active.length ?? 0) === 0);
}

/** Whether nothing but the kernel can answer: no pack settings, no layer values, no profile, no lock. */
function uncustomised(s: Snapshot): boolean {
  const trusted = s.project?.trusted;
  return (
    s.packs.every((p) => p.settings.length === 0) &&
    docEmpty(s.server) &&
    docEmpty(s.user) &&
    docEmpty(s.local) &&
    (trusted === null || trusted === undefined || (Object.keys(trusted.values ?? {}).length === 0 && trusted.profile === undefined)) &&
    Object.keys(s.managed.values ?? {}).length === 0 &&
    s.activeProfiles.length === 0
  );
}

/** Resolve every value in reach (or `ask.keys`) with its provenance and what did not apply. */
export function resolveValues(s: Snapshot, ask: ResolveAsk): ResolvedValues {
  const human = ask.principal.human;
  if (ask.keys === undefined && uncustomised(s)) return { values: KERNEL_VALUES(s.kernel, human), ignored: EMPTY };
  return new Resolution(s, human).run(ask.keys);
}

class Resolution {
  private readonly kernelRows = new Map<string, KernelKey>();
  private readonly providerRow: KernelKey | undefined;
  private readonly settings = new Map<string, { plugin: string; setting: SettingContribution; home: CustomiseLayer }>();
  private readonly ignored: Ignored[] = [];
  /** Every layer's candidates per key, in application order within the layer (weakest first). */
  private readonly candidates = new Map<string, Candidate[]>();

  private readonly s: Snapshot;
  private readonly human: boolean;

  constructor(s: Snapshot, human: boolean) {
    this.s = s;
    this.human = human;
    for (const row of s.kernel) {
      if (row.param === undefined) this.kernelRows.set(row.name, row);
    }
    this.providerRow = s.kernel.find((r) => r.param === "capability");
    for (const p of s.packs) {
      for (const setting of p.settings) this.settings.set(`${p.id}:${setting.key}`, { plugin: p.id, setting, home: p.home });
    }
  }

  run(keys: ReadonlyArray<string> | undefined): ResolvedValues {
    for (const [key, entry] of this.settings) this.offer(key, { layer: entry.home, value: entry.setting.default });
    for (const p of this.applied()) this.profileLayer(p);
    for (const layer of ["server", "user", "local"] as const) this.docLayer(layer, this.s[layer]);
    const project = this.s.project?.trusted;
    if (project !== null && project !== undefined) this.docLayer("project", project);
    const wanted = keys ?? this.allKeys();
    const values: Record<string, Resolved> = {};
    for (const key of wanted) {
      const r = this.resolve(key);
      if (r !== undefined) values[key] = r;
    }
    return { values, ignored: this.human ? this.ignored : EMPTY };
  }

  /** The kernel keys (a capability key only when some layer sets it) and every plugin setting. */
  private allKeys(): string[] {
    const keys = new Set<string>(this.kernelRows.keys());
    for (const key of this.candidates.keys()) keys.add(key);
    for (const key of this.settings.keys()) keys.add(key);
    return [...keys];
  }

  private spec(key: string): KeySpec | undefined {
    const row = this.kernelRows.get(key);
    if (row !== undefined) return { kind: "kernel", row };
    if (key.startsWith("@")) {
      const s = this.settings.get(key);
      return s === undefined ? undefined : { kind: "setting", ...s };
    }
    if (this.providerRow !== undefined && key.startsWith(PROVIDER_PREFIX) && CAPABILITY_PATTERN.test(key.slice(PROVIDER_PREFIX.length))) {
      return { kind: "kernel", row: this.providerRow };
    }
    return undefined;
  }

  private visible(spec: KeySpec): boolean {
    if (this.human) return true;
    return spec.kind === "kernel" ? spec.row.agentVisible : spec.setting.agentVisible === true;
  }

  private offer(key: string, c: Candidate): void {
    const list = this.candidates.get(key);
    if (list === undefined) this.candidates.set(key, [c]);
    else list.push(c);
  }

  /** Whether `key` may be set at `layer`, recording why not. */
  private admits(key: string, layer: CustomiseLayer, profile: Applied | undefined): boolean {
    const spec = this.spec(key);
    const at = profile?.id === undefined ? {} : { profile: profile.id };
    if (spec === undefined) {
      this.ignored.push({ layer, key, ...at, reason: "unknownKey" });
      return false;
    }
    if (spec.kind === "kernel") {
      if (layer === "project" && !spec.row.projectSettable) {
        this.ignored.push({ layer, key, ...at, reason: "notProjectSettable" });
        return false;
      }
      return true;
    }
    if (profile?.pack === true) {
      this.ignored.push({ layer, key, ...at, reason: "otherPluginsProfile" });
      return false;
    }
    const scope = spec.setting.scope;
    const inScope = layer === "local" ? scope.includes("project") : scope.includes(layer as "server" | "user" | "project");
    if (!inScope) this.ignored.push({ layer, key, ...at, reason: "notInScope" });
    return inScope;
  }

  private docLayer(layer: CustomiseLayer, doc: CustomiseDoc | undefined): void {
    for (const [key, value] of Object.entries(doc?.values ?? {})) {
      if (this.admits(key, layer, undefined)) this.offer(key, { layer, value });
    }
  }

  private profileLayer(p: Applied): void {
    for (const [key, value] of Object.entries(p.values)) {
      if (this.admits(key, p.layer, p)) this.offer(key, { layer: p.layer, value, profile: p.id });
    }
  }

  /** The definition of profile `id` and the layer it applies at, if any pack or `@local` pack has it. */
  private definition(id: string): { def: ProfileContribution; layer: CustomiseLayer; pack: boolean } | undefined {
    const colon = id.lastIndexOf(":");
    if (colon < 0) return undefined;
    const owner = id.slice(0, colon);
    const name = id.slice(colon + 1);
    for (const p of this.s.packs) {
      if (p.id !== owner) continue;
      const def = p.profiles.find((x) => x.name === name);
      // A pack's profile applies at `plugin`, a person's own at its pack's layer (§4.7).
      if (def !== undefined) return p.person === true ? { def, layer: p.home, pack: false } : { def, layer: "plugin", pack: true };
    }
    return undefined;
  }

  /** The profiles that apply, in application order (the person's `profiles.active` order, then the project's). */
  private applied(): Applied[] {
    const out: Applied[] = [];
    for (const a of this.s.activeProfiles) {
      const found = this.definition(a.id);
      if (found === undefined) {
        this.ignored.push({ layer: a.layer, profile: a.id, reason: "profileUnknown" });
      } else if (!a.current) {
        this.ignored.push({ layer: a.layer, profile: a.id, reason: "profileChanged" });
      } else {
        out.push({ id: a.id, layer: found.layer, pack: found.pack, values: found.def.values ?? {} });
      }
    }
    const named = this.s.project?.trusted?.profile;
    if (named !== undefined) {
      const found = this.definition(named);
      if (found === undefined) this.ignored.push({ layer: "project", profile: named, reason: "profileUnknown" });
      else out.push({ id: named, layer: "project", pack: found.pack, values: found.def.values ?? {} });
    }
    return out;
  }

  private resolve(key: string): Resolved | undefined {
    const spec = this.spec(key);
    if (spec === undefined || !this.visible(spec)) return undefined;
    const said = this.candidates.get(key) ?? [];
    // Per layer, the last candidate wins: explicit values are offered after the layer's profiles,
    // and profiles in the person's order.
    const ranked = [...said].sort((a, b) => rank(a) - rank(b));
    const plugin = spec.kind === "setting" ? { plugin: spec.plugin } : {};
    const kernelDefault: Candidate[] = spec.kind === "kernel" && spec.row.default !== null ? [{ layer: "kernel", value: spec.row.default }] : [];
    const chain = [...kernelDefault, ...ranked];
    const locked = this.s.managed.values !== undefined && Object.hasOwn(this.s.managed.values, key);
    const winner: Candidate | undefined = locked ? { layer: "managed", value: this.s.managed.values?.[key] } : chain.at(-1);
    if (winner === undefined) return this.view({ value: spec.kind === "kernel" ? spec.row.default : null, layer: "kernel", ...plugin, overrides: [] });
    const rest = locked ? chain : chain.slice(0, -1);
    const overrides: Overridden[] = rest.reverse().map((c) => ({ layer: c.layer, value: c.value }));
    return this.view({
      value: winner.value,
      layer: winner.layer,
      ...(winner.profile === undefined ? {} : { profile: winner.profile }),
      ...plugin,
      ...(locked ? { locked: true as const } : {}),
      overrides,
    });
  }

  /** A non-human caller sees the value and the layer's name, nothing more. */
  private view(r: Resolved): Resolved {
    return this.human ? r : { value: r.value, layer: r.layer };
  }
}

/** A candidate's place: its layer's, profiles before the layer's explicit value. */
function rank(c: Candidate): number {
  return ORDER.indexOf(c.layer) * 2 + (c.profile === undefined ? 1 : 0);
}

