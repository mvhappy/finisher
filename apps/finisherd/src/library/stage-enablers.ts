// Who enabled each library stage (8J Task 4 review, round 4, item iii; plugins-first-class §6.3 M5,
// "Decided (judge, 2026-11-30)"), and the bound it puts on the stage's runs, after §3.9's
// triggered workflows: a stage is standing automation, so each launch has its enabler's rights at
// the time of that launch, and a stage whose enabler no longer reaches the library launches
// nothing (the pump skips it; its rows stay pending until the enabler reaches it again or a
// person sets the stages).
//
// - **Recorded** (`libraries.stageEnablers`, libraries 0002) at `library.add` (its creator under
//   `""`: the default stages) and at every `library.set` of `stages`: a person's list is the
//   person's, every stage in it (so a person turns on a held stage, `stage-hold.ts`); an agent's
//   keeps the enabler of a stage it kept and records itself (`<kind>:<id>`) for one it adds; an
//   empty list records its setter under `""`. A person's principal whose request came from an
//   agent's process (`personPresent` false) is recorded as `agentProcess:<kind>:<id>`: never a
//   person, as an agent's (its reach is its principal's).
// - **Who enabled a stage** (`recordedEnablerOf`): its recorded enabler; for a default stage of an
//   empty list, the system for a stage that runs no plugin code or one of a plugin the app
//   installs, else who set the list; undefined when nothing was recorded (a row from before
//   libraries 0002). `enablerOf` falls back to the library's creator (a person: `library.add` is
//   human-only), the bound of a stage that cannot send data out; one that can is held instead.
// - **Reaching the library now** (`enablerReach`): the system and the server's own people (`local`,
//   `console`) always; a paired device while it is not revoked; a credential (`agent`, `mcp`,
//   `plugin`) while it is live and its principal holds `library.read` (`libraryReach`) and
//   `library.scan` (the scope `library.set` of `stages` needs). Anything else never.
import type { Principal } from "@finisher/contracts";
import { libraryReach } from "./reach.ts";

/** The enabler of a stage that runs as the server's own. */
export const SYSTEM_ENABLER = "system";
/** The key of who set the empty list (the default stages). */
const DEFAULTS = "";

export type Enablers = Readonly<Record<string, string>>;

/** `enablers` as stored, or `{}` when it cannot be read. */
export function parseEnablers(json: string | null | undefined): Enablers {
  try {
    const v = JSON.parse(json ?? "{}") as unknown;
    if (v === null || typeof v !== "object" || Array.isArray(v)) return {};
    return Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => typeof e[1] === "string"));
  } catch {
    return {};
  }
}

/** The enablers a new library records: its creator's default list (module docs). */
export const enablersAtAdd = (by: string): Enablers => ({ [DEFAULTS]: by });

/** The prefix of an enabler whose principal is a person's but whose request came from an agent's process (`personPresent` false, AM-Q6): never a person. */
const AGENT_PROCESS = "agentProcess:";

/** `by` set the list from an agent's process: recorded so, never as a person (module docs). */
export const agentProcessEnabler = (by: string): string => `${AGENT_PROCESS}${by}`;

/** Whether an enabler is a person (`principal-is.ts`: only `local`, `console` and `device` principals carry a subject). */
export function isPersonEnabler(enabler: string): boolean {
  const kind = enabler.slice(0, Math.max(0, enabler.indexOf(":")));
  return kind === "local" || kind === "console" || kind === "device";
}

/** The enablers after `by` sets the list `next` over `prev` (module docs). */
export function enablersAfter(prev: { readonly stages: ReadonlyArray<string>; readonly stageEnablers?: Enablers }, next: ReadonlyArray<string>, by: string): Enablers {
  if (next.length === 0) return { [DEFAULTS]: by };
  const kept = prev.stageEnablers ?? {};
  const person = isPersonEnabler(by);
  return Object.fromEntries(next.map((s) => [s, !person && prev.stages.includes(s) ? (kept[s] ?? by) : by]));
}

type EnabledLib = { readonly stages: ReadonlyArray<string>; readonly stageEnablers?: Enablers };
type EnabledSpec = { readonly name: string; readonly job?: unknown; readonly plugin?: string; readonly appInstalled?: boolean };

/** Who was recorded enabling `spec` in `lib`, else undefined (module docs). */
export function recordedEnablerOf(lib: EnabledLib, spec: EnabledSpec): string | undefined {
  const recorded = lib.stageEnablers ?? {};
  if (lib.stages.length > 0) return recorded[spec.name];
  // A stage that runs no plugin code (no job, no plugin named) or one of a plugin the app installs.
  if ((spec.job === undefined && spec.plugin === undefined) || spec.appInstalled === true) return SYSTEM_ENABLER;
  return recorded[DEFAULTS];
}

/** Who enabled `spec` in `lib`, its creator when nothing was recorded (module docs). */
export function enablerOf(lib: EnabledLib & { readonly createdBy: string }, spec: EnabledSpec): string {
  return recordedEnablerOf(lib, spec) ?? lib.createdBy;
}

/** Whether an enabler reaches library `library` now (module docs). */
export type EnablerReach = (enabler: string, library: string) => boolean;

export interface EnablerReachDeps {
  /** A live credential's principal (`auth/credentials.ts` `Credentials.lookup`), else undefined. */
  readonly credential: (kind: string, id: string) => Pick<Principal, "scopes"> | undefined;
  /** Whether a paired device is known and not revoked. */
  readonly device: (id: string) => boolean;
}

/** The production `EnablerReach` (module docs). */
export function enablerReach(d: EnablerReachDeps): EnablerReach {
  return (enabler, library) => {
    if (enabler === SYSTEM_ENABLER) return true;
    // From an agent's process: the principal's own reach (a non-person's for the hold, `isPersonEnabler`).
    if (enabler.startsWith(AGENT_PROCESS)) return enablerReach(d)(enabler.slice(AGENT_PROCESS.length), library);
    const at = enabler.indexOf(":");
    const [kind, id] = at < 0 ? [enabler, ""] : [enabler.slice(0, at), enabler.slice(at + 1)];
    if (kind === "local" || kind === "console") return true;
    if (kind === "device") return d.device(id);
    if (kind !== "agent" && kind !== "mcp" && kind !== "plugin") return false;
    const p = d.credential(kind, id);
    return p !== undefined && libraryReach(p, library) && p.scopes.includes("library.scan");
  };
}
