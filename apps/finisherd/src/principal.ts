// The principals this server binds in 5A (spec §3.2). `agent` and `mcp` come from credentials
// (Task 9); `device` (5B) and `plugin` (8) are reserved.
import { defaultScopes, isPersonsOwnDevice, OWNER_SUBJECT, type Principal } from "@finisher/contracts";
import type { AgentOrigin } from "./connections.ts";

export type { Principal } from "@finisher/contracts";

/** A connection that has not proved anything: it may only say hello (spec §4.2). */
export const ANONYMOUS: Principal = Object.freeze({
  kind: "anonymous",
  id: "",
  scopes: defaultScopes("anonymous"),
  projects: "*",
  branches: "*",
  human: false,
});

/** `fin` and scripts the user runs: proved with `local.key`. The owner's (arch D53), as is the console. */
export const LOCAL: Principal = Object.freeze({
  kind: "local",
  id: "local",
  scopes: defaultScopes("local"),
  projects: "*",
  branches: "*",
  human: false,
  subject: OWNER_SUBJECT,
});

/** A person at the server (`finisherd <command>`): proved with `console.key`. */
export const CONSOLE: Principal = Object.freeze({
  kind: "console",
  id: "console",
  scopes: defaultScopes("console"),
  projects: "*",
  branches: "*",
  human: true,
  subject: OWNER_SUBJECT,
});

/**
 * Whether a person is present (arch D53, #242): a person's principal whose connection's peer
 * process is neither an agent session's CLI's descendant nor a peer that cannot be cleared
 * (`Connections.agentOriginOf`, AM-Q6). Fails closed: an origin not cleared is not present.
 * The chain's human-only rule and every person check outside it ask this, never `human` alone.
 */
export function personPresent(p: { readonly human: boolean }, origin: (() => AgentOrigin | undefined) | undefined): boolean {
  // person-check: the presence predicate itself
  return p.human && origin?.() === undefined;
}

/**
 * A person's own device, with the person there (sub-project 9 plan decision P6): the one caller
 * that writes a personal customise key without `settings.admin` (`chain/authorize.ts`). Who the
 * device is is contracts' one predicate (`isPersonsOwnDevice`, which `mayCall` asks too); the
 * server adds presence. All three must hold:
 * - a paired device's principal (`device`): not the console, `fin`, an agent session, an MCP
 *   client or a plugin, whatever scopes they hold;
 * - a person's (it carries a subject and is `human`): a device row that names no person is not one;
 * - the person is present (`personPresent`): the device's key used from a process an agent
 *   session started, or one that cannot be cleared, is a program's request.
 * Presence is said by the call's origin, so a caller that passes none gets no waiver: unlike
 * `personPresent`, which the human-only rules ask and which reads no origin as a person's own
 * process, this fails closed (the chain always passes one).
 */
export function personsOwnDevice(p: Principal, origin: (() => AgentOrigin | undefined) | undefined): boolean {
  return origin !== undefined && isPersonsOwnDevice(p) && personPresent(p, origin);
}
