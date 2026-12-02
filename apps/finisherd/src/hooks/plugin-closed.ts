// Blocking hooks that fail closed, and the `HOOK_BLOCKED` each raises.
//
// A plugin's guard hooks fail closed while the plugin is not active (security review 2026-11-15;
// as `<layer>.unreadable` does for a layer, 7F Decision 8). An agent can crash a plugin on
// purpose (three `PLUGIN_CRASHED` job ends in ten minutes, `plugins/host/crash-loop.ts`, through
// the plugin's own commands with crafted arguments); if a crash loop removed its hooks, that
// would switch off a `PreMerge` or `PreCommand` guard. So while a code plugin is **enabled** but
// its state is `crashLoop` or `revoked` (or its manifest cannot be read: `unreadable`; or its store
// folder is gone: `storeMissing`, owner decision OD2, 7F plan Task 15), each of its handlers on a `blockingBefore` event that
// would receive the event (declared, `hooks:observe` granted, in reach: `plugins/host/hooks.ts`)
// blocks with `HOOK_BLOCKED {reason: <state>, plugin, pluginState}` and the fix below; no job
// runs. Observe-only, awaited and `PostCommand` handlers lapse. Only a person's disable or removal
// (or the owner's enable, which ends the crash loop) lifts them. A signed advisory's revocation
// disables the plugin but holds its guards the same way (8I Task 9, `disabledBy: advisory`, named
// in the details) until a person's disable acknowledges it or an approved reinstall clears it.
// A crash loop of one project
// (8J Task 1) blocks that project's events alone, `projectId` named, and the fix ends that
// project's loop (`plugin enable <id> --project <projectId>`).
//
// An **advisory** handler gives way (owner decision OD1, 2026-11-17; 7F plan Task 14): while the
// state is `crashLoop` or `revoked` (`LAPSES_WHEN_ADVISORY`; server-wide or the event's project's
// loop, at the run or answered at dispatch), a handler whose manifest says `onTimeout: allow` on
// an event outside `PLUGIN_ALWAYS_CLOSED` lapses as a failure `allow` lets through: a `failed`
// notice naming the plugin and its state (`lapsedDetail`), no job. A crash loop an agent causes
// never switches a guard off, but a handler its author marked advisory does not stop every
// command while the plugin is down. `unreadable` and `storeMissing` keep blocking every handler:
// with no manifest to read, nothing says which one is advisory. The manifest that says so is the
// one loaded for the install current at the handler's turn (#980 review, `plugins/host/hooks.ts`
// `closedNow`): keyed by id, version, folder and recorded tree hash, and only if the row is still
// that install, so an update that makes an advisory handler a guard mid-event blocks. It is as
// trusted as the code it runs (store Decision 16); any error deciding blocks `unreadable`.
//
// A **failure** that blocks (owner, 2026-11-15; `failsClosed` in `engine.ts`): a plugin handler's
// on every `blockingBefore` event (an agent could otherwise crash a plugin's `PreCommand` guard
// with crafted input and get its call through), and any layer's on `PreMerge` and `PreRender`
// (or with `onTimeout: block`). Its error names the hook (for a plugin: the plugin and the
// handler) and why (`failureBlockedError`), with what lifts it: fixing or disabling the hook, or
// `onTimeout: allow` for an advisory one, except a plugin handler on `PreMerge` or `PreRender`,
// which `allow` never loosens (`PLUGIN_ALWAYS_CLOSED`).
//
// A **trusted project whose hooks did not answer in time** (#781, a mount that stops answering):
// its `blockingBefore` events block (`lateBlockedError`) until its folder answers again.
import type { FinError, HookEvent } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { HookFailureKind } from "./process.ts";
import { installedBy } from "../plugins/provenance.ts";

export type PluginBlockState = "crashLoop" | "revoked" | "unreadable" | "storeMissing";

const WHY: Readonly<Record<PluginBlockState, string>> = {
  crashLoop: "is in a crash loop (it crashed three times within ten minutes)",
  revoked: "was revoked",
  unreadable: "has a manifest the server cannot read",
  storeMissing: "has its plugin files missing",
};

/** The states in which an advisory handler lapses instead of blocking (OD1): its manifest was read. */
export const LAPSES_WHEN_ADVISORY: ReadonlySet<PluginBlockState> = new Set<PluginBlockState>(["crashLoop", "revoked"]);

/** A lapsed advisory handler's notice detail: the plugin, its state and (a project's loop) the project. */
export function lapsedDetail(id: string, state: PluginBlockState, projectId?: string): string {
  const where = state === "crashLoop" && projectId !== undefined ? ` in project ${projectId}` : "";
  return `the plugin ${id} ${WHY[state]}${where}; its handler is advisory (onTimeout: allow), so it did not run and the call went on`;
}

/** What a `storeMissing` fix names: the installed version, and whether the plugin comes with the app (restored at start). */
export interface PluginInstall {
  readonly version: string;
  readonly bundled: boolean;
}

/** How a person puts a plugin's missing files back (`storeMissing`). */
export function reinstallFix(id: string, install?: PluginInstall): string {
  if (installedBy.restoredAtStart(install)) return "restart the server to restore its files from the app (reinstall Finisher if that does not)";
  return `reinstall it (finisherd plugin install ${id}${install === undefined ? "" : `@${install.version}`})`;
}

/** The fix a person is given: what lifts the blocker (`install`: named for `storeMissing`; `projectId`: one project's crash loop). */
export function pluginBlockedFix(id: string, state: PluginBlockState, install?: PluginInstall, projectId?: string): string {
  const back =
    state === "crashLoop"
      ? projectId === undefined
        ? `fix the plugin's crash and re-enable it (finisherd plugin enable ${id})`
        : `fix the plugin's crash and enable it again for the project (finisherd plugin enable ${id} --project ${projectId})`
      : state === "revoked"
        ? "install a version its revocation does not name (a bundled plugin: reinstall Finisher)"
        : state === "storeMissing"
          ? reinstallFix(id, install)
          : "restore its store folder (reinstall it)";
  return `the plugin ${id} ${WHY[state]}, so its blocking hooks fail closed: a person may ${back}, or disable it (finisherd plugin disable ${id}) or remove it to lift them`;
}

/** The fix of a plugin a signed advisory revoked and disabled, its guards held (8I Task 9). */
export const advisoryFix = (id: string): string =>
  `a signed advisory revoked the plugin ${id} and disabled it, and its blocking hooks fail closed until a person acknowledges it: disable it yourself (finisherd plugin disable ${id}), or update it to a version the advisory does not name (finisherd plugin update ${id})`;

/** `HOOK_BLOCKED` for a handler of a plugin that is not active. */
export function pluginBlockedError(
  event: HookEvent,
  b: { readonly hook: string; readonly reason: string; readonly layer: string },
  p: { readonly id: string; readonly state: PluginBlockState; readonly install?: PluginInstall; readonly projectId?: string; readonly disabledBy?: "advisory" },
): FinError {
  const project = p.state === "crashLoop" ? p.projectId : undefined;
  const advised = p.state === "revoked" && p.disabledBy === "advisory";
  const why = p.state === "storeMissing" ? "plugin files missing: reinstall" : advised ? `the plugin ${p.id} was revoked by a signed advisory` : `the plugin ${p.id} ${WHY[p.state]}${project === undefined ? "" : ` in project ${project}`}`;
  return finError(
    "HOOK_BLOCKED",
    `the ${event} hook ${b.hook} blocked this: ${why}${p.state === "storeMissing" ? ` (the plugin ${p.id})` : ""}, and its blocking hooks fail closed`,
    { hook: b.hook, reason: b.reason, event, layer: b.layer, plugin: p.id, pluginState: p.state, ...(project === undefined ? {} : { projectId: project }), ...(advised ? { disabledBy: "advisory" } : {}) },
    advised ? advisoryFix(p.id) : pluginBlockedFix(p.id, p.state, p.install, project),
  );
}

/** What failed, for a failure that blocked (`HookBlock.failure`). */
export interface HookBlockFailure {
  readonly kind: HookFailureKind;
  /** A timeout's seconds. */
  readonly timeoutS?: number;
  /** A plugin handler's plugin and handler. */
  readonly plugin?: { readonly id: string; readonly handler: string };
}

/** Why it blocked, as a person reads it after "it" (a plugin handler's `exit` is its process crashing). */
function failedWhy(f: HookBlockFailure): string {
  switch (f.kind) {
    case "timeout":
      return `did not answer within ${f.timeoutS ?? "its"} s`;
    case "exit":
      return f.plugin === undefined ? "exited with an error" : "crashed";
    case "signal":
      return "was killed by a signal";
    case "invalid":
      return "gave a bad reply";
    case "tooLarge":
      return "gave a reply over 64 KiB";
    case "unavailable":
      return "could not run";
  }
}

const WITHOUT: Partial<Record<HookEvent, string>> = { PreRender: "export", PreMerge: "merge" };

/** The events on which a plugin handler fails closed whatever its `onTimeout` (first-class spec §14 item 16). */
export const PLUGIN_ALWAYS_CLOSED: ReadonlySet<HookEvent> = new Set<HookEvent>(["PreMerge", "PreRender"]);

/** `HOOK_BLOCKED {reason: late}`: a trusted project's hooks (its hooks file, or a file it names) were not read in time (#781). */
export function lateBlockedError(event: HookEvent, b: { readonly hook: string; readonly layer: string }): FinError {
  return finError(
    "HOOK_BLOCKED",
    `the ${event} hook ${b.hook} blocked this: the project's finisher.hooks.json or a file it names did not answer in time, and the project's blocking hooks fail closed`,
    { hook: b.hook, reason: "late", event, layer: b.layer },
    "the project's folder did not answer (a network share or a mount that stopped responding?): make it reachable again, then retry",
  );
}

/** `HOOK_BLOCKED` for a hook whose failure blocked: the hook, why, and what lifts it. */
export function failureBlockedError(event: HookEvent, b: { readonly hook: string; readonly reason: string; readonly layer: string }, f: HookBlockFailure): FinError {
  const base = { hook: b.hook, reason: b.reason, event, layer: b.layer };
  const timeoutS = f.timeoutS === undefined ? {} : { timeoutS: f.timeoutS };
  const p = f.plugin;
  if (p !== undefined) {
    return finError(
      "HOOK_BLOCKED",
      `the ${event} hook ${b.hook} blocked this: the plugin ${p.id}'s handler ${p.handler} ${failedWhy(f)}, and a plugin's blocking hooks fail closed`,
      { ...base, plugin: p.id, handler: p.handler, failure: f.kind, ...timeoutS },
      PLUGIN_ALWAYS_CLOSED.has(event)
        ? `fix or update the plugin ${p.id}, or disable it (finisherd plugin disable ${p.id})`
        : `fix or update the plugin ${p.id}, or disable it (finisherd plugin disable ${p.id}); if its handler ${p.handler} is advisory, set its "onTimeout": "allow" in the plugin's manifest`,
    );
  }
  return finError(
    "HOOK_BLOCKED",
    `the ${event} hook ${b.hook} (${b.layer}) blocked this: it ${failedWhy(f)}, and it fails closed`,
    { ...base, failure: f.kind, ...timeoutS },
    `fix or disable hook \`${b.hook}\` (\`${b.layer}\`), or set its \`onTimeout: allow\` to ${WITHOUT[event] ?? "go on"} without it`,
  );
}
