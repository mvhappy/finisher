// The principals this server binds in 5A (spec §3.2). `agent` and `mcp` come from credentials
// (Task 9); `device` (5B) and `plugin` (8) are reserved.
import { defaultScopes, OWNER_SUBJECT, type Principal } from "@finisher/contracts";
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

export function isProved(p: Principal): boolean {
  return p.kind !== "anonymous";
}

/**
 * Whether a person is present (arch D53, #242): a person's principal whose connection's peer
 * process is neither an agent session's CLI's descendant nor a peer that cannot be cleared
 * (`Connections.agentOriginOf`, AM-Q6). Fails closed: an origin not cleared is not present.
 * The chain's human-only rule and every person check outside it ask this, never `human` alone.
 */
export function personPresent(p: { readonly human: boolean }, origin: (() => AgentOrigin | undefined) | undefined): boolean {
  return p.human && origin?.() === undefined;
}
