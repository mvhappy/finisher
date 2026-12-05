// Who a principal is, asked by name (arch D53, #309): callers ask these instead of comparing a
// principal's `kind`, and an RPC rule names who may call it (`RpcRule.only`) as one of the
// `RULE_WHO` predicates. Pure functions; each reads only the members it names, so a decoded
// `Principal` and a record's `{kind, id}` (a job's owner, its rights) can both ask.
import { Schema } from "effect";
import type { PrincipalKind } from "./auth.ts";

/**
 * The person a principal is, as an opaque id (D53): 1–64 characters of `[a-z0-9_-]`, starting
 * with a letter or a digit, so that it is a plain path part. Only person principals carry one
 * (`local`, `console`, `device`); an agent, MCP or plugin principal is not a person.
 */
export const SubjectIdSchema = Schema.String.check(Schema.isPattern(/^[a-z0-9][a-z0-9_-]{0,63}$/));
export type SubjectId = typeof SubjectIdSchema.Type;

/** The one subject of the open core: the server's owner (reserved; D53, plan design point 2). */
export const OWNER_SUBJECT: SubjectId = "owner";

type Kinded = { readonly kind: string };
type Named = { readonly kind: string; readonly id: string };
type Subjected = { readonly subject?: string | undefined };

/** Proved by a key or a credential: anything but `anonymous`. */
export const isProved = (p: Kinded): boolean => p.kind !== "anonymous";
/** A person: the principal carries a subject (D53). */
export const isPerson = (p: Subjected): boolean => p.subject !== undefined;
/** The server's owner. */
export const isOwner = (p: Subjected): boolean => p.subject === OWNER_SUBJECT;
/** `fin` on this machine, proved with `local.key`. */
export const isLocalCli = (p: Kinded): boolean => p.kind === "local";
/** A person at the server (`finisherd <command>`), proved with `console.key`. */
export const isConsole = (p: Kinded): boolean => p.kind === "console";
/** A paired device (the app). */
export const isDevice = (p: Kinded): boolean => p.kind === "device";
/**
 * A person's own device (sub-project 9 plan decision P6): a paired device whose principal is a
 * person's (it carries a subject and is `human`). The one statement of who the personal waiver
 * admits: `mayCall` asks it as it is, and the server asks it with the person present
 * (`apps/finisherd/src/principal.ts` `personsOwnDevice`), so a condition added here reaches both.
 */
// person-check: who the principal is; the server's chain asks presence beside it
export const isPersonsOwnDevice = (p: Kinded & Subjected & { readonly human: boolean }): boolean => isDevice(p) && isPerson(p) && p.human;
/** An agent session's own credential. */
export const isAgentSession = (p: Kinded): boolean => p.kind === "agent";
/** Acts for an agent: a session's credential, or an MCP client's (confined to its project). */
export const actsForAgent = <P extends Kinded>(p: P): p is P & { readonly kind: "agent" | "mcp" } => p.kind === "agent" || p.kind === "mcp";
/** Proved with a minted or paired credential, not a server key file. */
export const isCredential = (p: Kinded): boolean => p.kind === "agent" || p.kind === "mcp" || p.kind === "device" || p.kind === "plugin";
/** Its credential can be revoked, closing its connections. */
export const isRevocable = (p: Kinded): boolean => p.kind === "agent" || p.kind === "mcp" || p.kind === "device";
/** The same principal: kind and id. */
export const samePrincipal = (a: Named, b: Named): boolean => a.kind === b.kind && a.id === b.id;
/** The agent session a principal is (its id), or `undefined` for every other kind. */
export const agentSessionIdOf = (p: Named): string | undefined => (p.kind === "agent" ? p.id : undefined);

/**
 * Who may call an RPC whatever scopes it holds (`RpcRule.only`): one name per kind set the
 * rules use. Any other principal is `SCOPE_DENIED {reason: "principalKind"}`, whose details
 * list `kinds` in this order.
 */
export type RuleWho = "sessionDrivers" | "childDrivers" | "sessionOwn" | "people" | "consoleOnly" | "pairedDevices";

const who = (kinds: ReadonlyArray<PrincipalKind>) => ({ kinds, test: (p: Kinded): boolean => (kinds as ReadonlyArray<string>).includes(p.kind) });

export const RULE_WHO: { readonly [W in RuleWho]: { readonly kinds: ReadonlyArray<PrincipalKind>; readonly test: (p: Kinded) => boolean } } = {
  /** Who drives agent sessions: people, through `fin` (`local`), the console and the app (7A Decision 15). */
  sessionDrivers: who(["local", "console", "device"]),
  /**
   * Who drives a session's children (7B Decision 16): people, and a parent session, which
   * `agentChainHooks().authorize` admits for its own children only.
   */
  childDrivers: who(["local", "console", "device", "agent"]),
  /** The only kind with a session of its own. */
  sessionOwn: who(["agent"]),
  /** People's own principals (7B Decision 7: rule writes and project trust; never `local`, `agent`, `mcp`). */
  people: who(["console", "device"]),
  /** A person at the server's console (7D Decision 19). */
  consoleOnly: who(["console"]),
  /**
   * A paired device (the app) only (remote ingest, Decision 5): its own upload sessions. Not the
   * console, which holds `project.ingest` too (unlike `deviceOnly`, which is `CONSENT_UI_ONLY`).
   */
  pairedDevices: who(["device"]),
};
