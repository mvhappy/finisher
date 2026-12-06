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
// `local` with `project`); no profile sets one (validation refuses it in every pack's profiles).
//
// Values are checked against what their key takes (`values.ts`): a plugin setting against its
// declaration at every layer, a project-layer value against its kernel shape and for a path (§4.3:
// a project-layer value is never a path); one that does not fit is listed `invalidValue` or
// `pathValue` and the next weaker layer answers.
//
// A personal key (sub-project 9 plan decision P6: a row the kernel table marks `personal`) is set
// by the `user` layer's own values only: at any other layer, and from any profile, it is listed
// `notInScope` (`notProjectSettable` in a project file), and a value over its row's cap `tooLarge`.

import { CAPABILITY_PATTERN } from "@finisher/contracts/customise-keys";
import type { CustomiseDoc, KernelKey, SettingContribution } from "@finisher/core-types";
import { findProfile } from "./packs.ts";
import { kernelValueProblem, kernelValueTooLarge, settingProjectProblem, settingValueOk, valueTooLarge as tooLarge } from "./values.ts";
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
  readonly values: Readonly<Record<string, unknown>>;
}

/** A key the resolver knows: a kernel row, or one plugin's own setting. */
type KeySpec =
  | { readonly kind: "kernel"; readonly row: KernelKey }
  | { readonly kind: "setting"; readonly plugin: string; readonly setting: SettingContribution; readonly home: CustomiseLayer };

const PROVIDER_PREFIX = "defaults.provider.";

const PROFILES_ACTIVE = "profiles.active";

/** A deep-frozen copy: what callers receive may be shared and must not change the table. */
function frozen<T>(v: T): T {
  if (v !== null && typeof v === "object") {
    const copy = (Array.isArray(v) ? v.map(frozen) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, frozen(x)]))) as T;
    return Object.freeze(copy);
  }
  return v;
}

const NO_OVERRIDES: ReadonlyArray<Overridden> = Object.freeze([]);

interface KernelCache {
  readonly human: Readonly<Record<string, Resolved>>;
  readonly agent: Readonly<Record<string, Resolved>>;
  /** Each row's default, deep-frozen. */
  readonly defaults: ReadonlyMap<KernelKey, unknown>;
}

const kernelCache = new WeakMap<ReadonlyArray<KernelKey>, KernelCache>();

function kernelOf(table: ReadonlyArray<KernelKey>): KernelCache {
  let cached = kernelCache.get(table);
  if (cached === undefined) {
    const defaults = new Map<KernelKey, unknown>(table.map((row) => [row, frozen(row.default)]));
    const build = (forHuman: boolean) => {
      const out: Record<string, Resolved> = {};
      for (const row of table) {
        if (row.param !== undefined || (!forHuman && !row.agentVisible)) continue;
        const value = defaults.get(row);
        out[row.name] = Object.freeze(forHuman ? { value, layer: "kernel" as const, overrides: NO_OVERRIDES } : { value, layer: "kernel" as const });
      }
      return Object.freeze(out);
    };
    cached = { human: build(true), agent: build(false), defaults };
    kernelCache.set(table, cached);
  }
  return cached;
}

/**
 * The kernel defaults of `table` as resolved values (the fast path: with no customisation at all
 * a lookup is this map). Computed once per table; deep-frozen.
 */
export function KERNEL_VALUES(table: ReadonlyArray<KernelKey>, human: boolean): Readonly<Record<string, Resolved>> {
  const cached = kernelOf(table);
  return human ? cached.human : cached.agent;
}

/** The fast path for named keys: kernel rows from the map, a capability key at its kernel default. */
function kernelPick(table: ReadonlyArray<KernelKey>, human: boolean, keys: ReadonlyArray<string>): Record<string, Resolved> {
  const map = KERNEL_VALUES(table, human);
  const provider = table.find((r) => r.param === "capability");
  const out: Record<string, Resolved> = {};
  for (const key of keys) {
    const hit = map[key];
    if (hit !== undefined) out[key] = hit;
    else if (provider !== undefined && (human || provider.agentVisible) && isCapabilityKey(key)) {
      const value = kernelOf(table).defaults.get(provider);
      out[key] = human ? { value, layer: "kernel", overrides: NO_OVERRIDES } : { value, layer: "kernel" };
    }
  }
  return out;
}

function isCapabilityKey(key: string): boolean {
  return key.startsWith(PROVIDER_PREFIX) && CAPABILITY_PATTERN.test(key.slice(PROVIDER_PREFIX.length));
}

const EMPTY: ReadonlyArray<Ignored> = Object.freeze([]);

function docEmpty(d: CustomiseDoc | undefined): boolean {
  return d === undefined || (Object.keys(d.values ?? {}).length === 0 && d.profiles === undefined);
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
export function resolveValues(snapshot: Snapshot, ask: ResolveAsk): ResolvedValues {
  const human = ask.audience === "person";
  // The project layer is read only for a request that names a project (a server-wide read never
  // sees a project file, its named profile included).
  const s = ask.projectId === undefined ? withoutProject(snapshot) : snapshot;
  if (uncustomised(s)) {
    return { values: ask.keys === undefined ? KERNEL_VALUES(s.kernel, human) : kernelPick(s.kernel, human, ask.keys), ignored: EMPTY };
  }
  return new Resolution(s, human).run(ask.keys);
}

function withoutProject(s: Snapshot): Snapshot {
  if (s.project === undefined) return s;
  const { project: _project, ...rest } = s;
  return rest;
}

class Resolution {
  private readonly kernelRows = new Map<string, KernelKey>();
  private readonly providerRow: KernelKey | undefined;
  private readonly settings = new Map<string, { plugin: string; setting: SettingContribution; home: CustomiseLayer }>();
  private readonly ignored: Ignored[] = [];
  /** `managed` locks whose value does not fit their key: they lock at the key's default. */
  private readonly badLocks = new Set<string>();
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
    const managed = this.managedKeys();
    const wanted = keys ?? this.allKeys(managed);
    const values: Record<string, Resolved> = {};
    for (const key of wanted) {
      const r = this.resolve(key);
      if (r !== undefined) values[key] = r;
    }
    return { values, ignored: this.human ? this.ignored : EMPTY };
  }

  /**
   * The keys `managed` locks that the resolver knows; an unknown one is listed `ignored`. A lock
   * whose value is not what its key takes still locks (`managed` never fails open), at the key's
   * default, and is listed `invalidValue`.
   */
  private managedKeys(): string[] {
    const known: string[] = [];
    for (const [key, value] of Object.entries(this.s.managed.values ?? {})) {
      const spec = this.spec(key);
      if (spec === undefined) {
        this.ignored.push({ layer: "managed", key, reason: "unknownKey" });
        continue;
      }
      known.push(key);
      // The shape first (never recursive), then the size: a lock that fails either locks at the default.
      const fits = spec.kind === "kernel" ? kernelValueProblem(spec.row, key, value) === undefined && !kernelValueTooLarge(spec.row, value) : settingValueOk(spec.setting, value) && !tooLarge(value);
      if (!fits) {
        this.badLocks.add(key);
        this.ignored.push({ layer: "managed", key, reason: "invalidValue" });
      }
    }
    return known;
  }

  /** The kernel keys (a capability key only when some layer or `managed` sets it) and every plugin setting. */
  private allKeys(managed: ReadonlyArray<string>): string[] {
    const keys = new Set<string>(this.kernelRows.keys());
    for (const key of this.candidates.keys()) keys.add(key);
    for (const key of this.settings.keys()) keys.add(key);
    for (const key of managed) keys.add(key);
    return [...keys];
  }

  private spec(key: string): KeySpec | undefined {
    const row = this.kernelRows.get(key);
    if (row !== undefined) return { kind: "kernel", row };
    if (key.startsWith("@")) {
      const s = this.settings.get(key);
      return s === undefined ? undefined : { kind: "setting", ...s };
    }
    if (this.providerRow !== undefined && isCapabilityKey(key)) {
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

  /** Whether `key` may be set to `value` at `layer`, recording why not. */
  private admits(key: string, layer: CustomiseLayer, profile: Applied | undefined, value: unknown): boolean {
    const spec = this.spec(key);
    const at = profile?.id === undefined ? {} : { profile: profile.id };
    const refuse = (reason: Ignored["reason"]) => {
      this.ignored.push({ layer, key, ...at, reason });
      return false;
    };
    if (spec === undefined) return refuse("unknownKey");
    if (spec.kind === "kernel") {
      if (layer === "project" && !spec.row.projectSettable) return refuse("notProjectSettable");
      // A personal key is the person's own: no other layer carries it, and no profile does.
      if (spec.row.personal === true && (layer !== "user" || profile !== undefined)) return refuse("notInScope");
      const problem = kernelValueProblem(spec.row, key, value);
      return problem !== undefined ? refuse(problem) : kernelValueTooLarge(spec.row, value) ? refuse("tooLarge") : true;
    }
    // A plugin's own setting is set by its default and the layers, never by a profile (fc §4.7;
    // validation refuses one in every pack's profiles, a person's own too).
    if (profile !== undefined) return refuse("pluginKeyFromProfile");
    const scope = spec.setting.scope;
    const inScope = layer === "local" ? scope.includes("project") : scope.includes(layer as "server" | "user" | "project");
    if (!inScope) return refuse("notInScope");
    if (!settingValueOk(spec.setting, value)) return refuse("invalidValue");
    const problem = layer === "project" ? settingProjectProblem(spec.setting, value) : undefined;
    return problem !== undefined ? refuse(problem) : tooLarge(value) ? refuse("tooLarge") : true;
  }

  private docLayer(layer: CustomiseLayer, doc: CustomiseDoc | undefined): void {
    // `profiles.active` is a kernel value stored beside the others (Decided here 4), set by a person
    // in `user` or `local` only (fc §4.7): a `server` file's list is listed `notInScope`.
    if (doc?.profiles !== undefined && layer === "server") this.ignored.push({ layer, key: PROFILES_ACTIVE, reason: "notInScope" });
    else if (doc?.profiles !== undefined && this.admits(PROFILES_ACTIVE, layer, undefined, doc.profiles.active)) {
      this.offer(PROFILES_ACTIVE, { layer, value: doc.profiles.active });
    }
    for (const [key, value] of Object.entries(doc?.values ?? {})) {
      // `profiles.active` lives only in a layer's `profiles` key (Decided here 4), the one source
      // the snapshot's `activeProfiles` reads too; under `values` it is ignored `misplacedKey`.
      if (key === PROFILES_ACTIVE) {
        this.ignored.push({ layer, key, reason: "misplacedKey" });
        continue;
      }
      if (this.admits(key, layer, undefined, value)) this.offer(key, { layer, value });
    }
  }

  private profileLayer(p: Applied): void {
    for (const [key, value] of Object.entries(p.values)) {
      if (this.admits(key, p.layer, p, value)) this.offer(key, { layer: p.layer, value, profile: p.id });
    }
  }

  /** The profiles that apply, in application order (the person's `profiles.active` order, then the project's). */
  private applied(): Applied[] {
    const out: Applied[] = [];
    for (const a of this.s.activeProfiles) {
      const found = findProfile(this.s.packs, a.id);
      if (found === undefined) {
        this.ignored.push({ layer: a.layer, profile: a.id, reason: "profileUnknown" });
      } else if (!a.current) {
        this.ignored.push({ layer: a.layer, profile: a.id, reason: "profileChanged" });
      } else {
        out.push({ id: a.id, layer: found.layer, values: found.def.values ?? {} });
      }
    }
    const named = this.s.project?.trusted?.profile;
    if (named !== undefined) {
      const found = findProfile(this.s.packs, named);
      if (found === undefined) this.ignored.push({ layer: "project", profile: named, reason: "profileUnknown" });
      else out.push({ id: named, layer: "project", values: found.def.values ?? {} });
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
    const kernelValue = spec.kind === "kernel" ? kernelOf(this.s.kernel).defaults.get(spec.row) : null;
    const kernelDefault: Candidate[] = kernelValue !== null ? [{ layer: "kernel", value: kernelValue }] : [];
    const chain = [...kernelDefault, ...ranked];
    const locked = this.s.managed.values !== undefined && Object.hasOwn(this.s.managed.values, key);
    const lockedValue = !this.badLocks.has(key) ? this.s.managed.values?.[key] : spec.kind === "setting" ? spec.setting.default : kernelValue;
    const winner: Candidate | undefined = locked ? { layer: "managed", value: lockedValue } : chain.at(-1);
    if (winner === undefined) return this.view({ value: kernelValue, layer: "kernel", ...plugin, overrides: NO_OVERRIDES });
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

