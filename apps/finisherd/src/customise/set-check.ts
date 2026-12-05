// What `customise.set` may write (8I Task 10; plugins-first-class §4.3, §4.8): pure over the
// snapshot of the layer's scope, it names what the key is and refuses what no layer may hold. The
// type checks are the resolver's own (`values.ts`, `refs.ts`), so a value `set` accepts is one the
// resolver applies at that layer, and the other way round.
//
// - `folder` is reserved (owner answer 3): `INVALID_REQUEST {field: layer, reason: reserved}`.
// - A key is a kernel key (a `defaults.provider.<capability>` key included), `profiles.active`, an
//   installed plugin's own setting `@pub/name:<key>` (a switched-off plugin's too: `declared`), or
//   an alias `names.<kind>.<short>`; anything else, a plugin not installed included, is
//   `CUSTOMISE_KEY_UNKNOWN`.
// - `profiles.active` is a person's `user` or `local` choice (fc §4.7): at `server` it is
//   `INVALID_REQUEST {field: layer, reason: outsideScope}`, as the readers ignore it there.
// - A personal key (sub-project 9 plan decision P6: a row the kernel table marks `personal`) is
//   set at `user` only: `CUSTOMISE_NOT_PROJECT_SETTABLE` at `project`, `INVALID_REQUEST {field:
//   layer, reason: outsideScope}` at `server` and `local`, as the readers ignore it there. Its
//   value is inline: checked for its kind and depth (`inline.ts`; a language tag's length is part
//   of its kind), then a document for its size (contracts' `inlineValueBytes`, the one measure a
//   client calls too) against the row's cap, `CUSTOMISE_VALUE_TOO_LARGE {key, max, size}`, before
//   anything is written.
// - A value whose JSON is longer than an answer carries (`CUSTOMISE_VALUE_JSON_MAX`) is
//   `INVALID_REQUEST {field: value, reason: tooLarge}`: `customise.get` must be able to return it.
// - A key `managed` locks is `CUSTOMISE_LOCKED`; removing it is allowed (it changes nothing that applies).
// - The `project` layer takes only project-settable kernel keys and alias kinds
//   (`CUSTOMISE_NOT_PROJECT_SETTABLE`); `local` takes any (a stricter QA profile is the person's,
//   in `local`, fc §4.3). A plugin key goes only where its `scope` names: `server` and `user` by
//   name (else `INVALID_REQUEST {field: layer, reason: outsideScope}`), `project` and `local` when it
//   lists `project` (else `CUSTOMISE_NOT_PROJECT_SETTABLE`), as the resolver reads them.
// - A value is checked as the resolver checks it at that layer (`INVALID_REQUEST {field: value,
//   reason: invalidValue | pathValue}`); `profiles.active` names only profiles in reach
//   (`PROFILE_UNKNOWN`). `null` removes the key.

import { CUSTOMISE_VALUE_JSON_MAX, type FinError } from "@finisher/contracts";
import { ALIAS_KINDS, CAPABILITY_PATTERN } from "@finisher/contracts/customise-keys";
import type { AliasKind, KernelKey } from "@finisher/core-types";
import { finError } from "../errors.ts";
import { findProfile, splitId } from "./packs.ts";
import { aliasOk, isContentName, refLooksLikePath } from "./refs.ts";
import type { Snapshot, SnapshotPack } from "./types.ts";
import { cappedBytes, kernelValueProblem, settingProjectProblem, settingValueOk, valueTooLarge } from "./values.ts";

/** The layers `customise.set` names. */
export type SetLayer = "server" | "user" | "local" | "project" | "folder";

export interface SetAsk {
  readonly layer: SetLayer;
  readonly projectId?: string;
  readonly key: string;
  readonly value: unknown;
}

/** Where in a layer document the key lives. */
export type Target = { readonly where: "values"; readonly key: string } | { readonly where: "profiles" } | { readonly where: "names"; readonly kind: AliasKind; readonly short: string };

export interface Checked {
  /** The layer written (never `folder`). */
  readonly layer: Exclude<SetLayer, "folder">;
  readonly target: Target;
  /** `null` removes the key. */
  readonly value: unknown;
  /** fc §4.3's guarded keys: their writes are recorded without the value (and are what Task 15's evidence watches). */
  readonly guarded: boolean;
  /** The value may stand in an audit row (a boolean, a number or a ref; never a free string). */
  readonly auditable: boolean;
  /** A personal key (its kernel row says so): a write of the value its layer already holds is not written again (`write.ts`). */
  readonly personal: boolean;
}

const PROVIDER_PREFIX = "defaults.provider.";
const PROFILES_ACTIVE = "profiles.active";
const NAMES_PREFIX = "names.";

const invalid = (field: string, reason: string, key?: string): FinError => finError("INVALID_REQUEST", `customise.set: ${field} ${reason}${key === undefined ? "" : ` (${key})`}`, { field, reason, ...(key === undefined ? {} : { key }) });
const unknownKey = (key: string): FinError => finError("CUSTOMISE_KEY_UNKNOWN", `no customisable key ${key}`, { key }, "list the keys with `finisherd customise get`");
const personalTooLarge = (key: string, max: number, size: number): FinError => finError("CUSTOMISE_VALUE_TOO_LARGE", `the value of ${key} is ${size} bytes as indented JSON, more than the ${max} it holds`, { key, max, size }, "send a smaller value");
const notProjectSettable = (key: string): FinError => finError("CUSTOMISE_NOT_PROJECT_SETTABLE", `${key} cannot be set for a project`, { key }, "set it on the server or user layer");

/** The kernel row of `key`: its own, or the capability row for `defaults.provider.<capability>`. */
function kernelRow(kernel: ReadonlyArray<KernelKey>, key: string): KernelKey | undefined {
  const own = kernel.find((r) => r.param === undefined && r.name === key);
  if (own !== undefined) return own;
  if (!key.startsWith(PROVIDER_PREFIX) || !CAPABILITY_PATTERN.test(key.slice(PROVIDER_PREFIX.length))) return undefined;
  return kernel.find((r) => r.param === "capability");
}

/**
 * Checks `ask` against snapshot `s` (the project's for `local` and `project`) and the settings every
 * installed plugin declares (`declared`, `LayerSources.declared`); throws the refusal.
 */
export function checkSet(s: Snapshot, ask: SetAsk, declared: ReadonlyArray<Pick<SnapshotPack, "id" | "settings">> = []): Checked {
  const checked = checkShape(s, ask, declared);
  // The size after the shape, as the readers ask it: a wrong type is `invalidValue` whatever its length.
  if (checked.value !== null && valueTooLarge(checked.value)) {
    throw finError("INVALID_REQUEST", `customise.set: the value of ${ask.key} is longer than ${CUSTOMISE_VALUE_JSON_MAX} characters as JSON`, { field: "value", reason: "tooLarge", key: ask.key, max: CUSTOMISE_VALUE_JSON_MAX });
  }
  return checked;
}

function checkShape(s: Snapshot, ask: SetAsk, declared: ReadonlyArray<Pick<SnapshotPack, "id" | "settings">>): Checked {
  const { key, value } = ask;
  if (ask.layer === "folder") throw invalid("layer", "reserved");
  const layer = ask.layer;
  const forProject = layer === "local" || layer === "project";
  if (forProject && ask.projectId === undefined) throw invalid("projectId", "required");
  if (!forProject && ask.projectId !== undefined) throw invalid("projectId", "notForLayer");
  if (value === undefined) throw invalid("value", "invalidValue", key);
  const removing = value === null;

  if (key.startsWith(NAMES_PREFIX)) {
    const [, kind, short, ...rest] = key.split(".");
    const row = ALIAS_KINDS.find((k) => k.kind === kind);
    if (row === undefined || short === undefined || rest.length > 0) throw unknownKey(key);
    if (!isContentName(short)) throw invalid("key", "invalidAlias", key);
    if (layer === "project" && !row.projectSettable) throw notProjectSettable(key);
    if (!removing && !aliasOk(row.kind, short, value)) throw invalid("value", typeof value === "string" && refLooksLikePath(value) ? "pathValue" : "invalidValue", key);
    return { layer, target: { where: "names", kind: row.kind, short }, value, guarded: row.guarded, auditable: !row.guarded, personal: false };
  }

  const locked = !removing && Object.hasOwn(s.managed.values ?? {}, key);

  if (key.startsWith("@")) {
    const parts = splitId(key);
    const owner = parts === undefined ? undefined : (s.packs.find((p) => p.id === parts.owner) ?? declared.find((p) => p.id === parts.owner));
    const setting = owner?.settings.find((x) => x.key === parts?.local);
    if (setting === undefined) throw unknownKey(key);
    if (locked) throw lockedBy(key);
    const scope = setting.scope;
    if (forProject && !scope.includes("project")) throw notProjectSettable(key);
    if (!forProject && !scope.includes(layer)) throw invalid("layer", "outsideScope", key);
    if (!removing) {
      if (!settingValueOk(setting, value)) throw invalid("value", "invalidValue", key);
      if (layer === "project" && settingProjectProblem(setting, value) !== undefined) throw invalid("value", "pathValue", key);
    }
    // A free string (or a secret's reference) is never an audit row's value.
    const auditable = setting.type === "bool" || setting.type === "int" || setting.type === "number" || setting.type === "enum";
    return { layer, target: { where: "values", key }, value, guarded: false, auditable, personal: false };
  }

  const row = kernelRow(s.kernel, key);
  if (row === undefined) throw unknownKey(key);
  if (locked) throw lockedBy(key);
  if (layer === "project" && !row.projectSettable) throw notProjectSettable(key);
  if (row.personal === true && layer !== "user") throw layer === "project" ? notProjectSettable(key) : invalid("layer", "outsideScope", key);
  if (!removing) {
    const problem = kernelValueProblem(row, key, value);
    if (problem !== undefined) throw invalid("value", problem, key);
    const capped = cappedBytes(row, value);
    if (capped !== undefined && capped.size > capped.max) throw personalTooLarge(key, capped.max, capped.size);
  }
  if (key === PROFILES_ACTIVE) {
    if (layer === "server") throw invalid("layer", "outsideScope", key);
    if (!removing) for (const id of value as string[]) if (findProfile(s.packs, id) === undefined) throw finError("PROFILE_UNKNOWN", `no pack in reach defines the profile ${id}`, { id }, "install the pack that defines it, or name another profile");
    return { layer, target: { where: "profiles" }, value, guarded: row.guarded, auditable: false, personal: false };
  }
  return { layer, target: { where: "values", key }, value, guarded: row.guarded, auditable: !row.guarded && row.type.shape === "ref", personal: row.personal === true };
}

const lockedBy = (key: string): FinError => finError("CUSTOMISE_LOCKED", `${key} is fixed by the server's managed settings`, { key, by: "managed" }, "ask whoever manages this server to change managed-settings.json");
