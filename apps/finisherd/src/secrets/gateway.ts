// `ModelGateway` (sub-project 7 §10; arch D52): the built-in loop's only path to a model. The
// interface owns the model call: the loop asks it for a session's client and streams requests
// through it, never holding a credential. An implementation meters from the `retry`, `failed`
// and `done` costs of its own stream, and may refuse an attempt by throwing a `FinError` from
// `stream` before any byte is sent (the hosted one on managed credits: `PROVIDER_AUTH {reason:
// "credits"}`); it has no model list (the catalogue is the source; one that offers fewer models
// refuses others with `MODEL_UNKNOWN {reason: "notOffered"}` from `client`).
//
// `LocalModelGateway` is the open core's (plan 7A Decision 23): the `openrouter` preset gets the
// project's OpenRouter key, else the server's default, opened for one attempt, the buffer it
// was opened into zero-filled when the attempt settles. A session that is not running gets no
// key. The first grant per session and every refusal are audited. The `local` preset passes
// through with no key and no running check; its first use per session (a request about to be
// sent) is audited as a `grant` naming `local`, never the endpoint's address (spec §10, #332).
//
// What zero-filling does and does not do (review L1): `f` receives the key as a JS string,
// because the HTTP client needs one; strings are immutable and live until the garbage
// collector reclaims them, so that copy cannot be wiped. Only the store's plaintext buffer is
// zero-filled. The bound is that the string is made per request and never kept or logged.
import type { ModelClient, ModelStreamEvent } from "../agent/builtin/compat.ts";
import type { ModelRequest, Preset } from "../agent/builtin/request.ts";
import type { Clock } from "../agent/clock.ts";
import { FinError } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { SecretStore } from "./store.ts";

/** One audit record (5A's `Audit` in 7A-2; the `grant` kind). Never holds a value. */
export interface GrantAudit {
  readonly kind: "grant";
  readonly outcome: "granted" | "denied";
  readonly provider: "openrouter" | "local";
  readonly sessionId: string;
  readonly projectId: string;
  /** The key used: its id and whether it is the project's or the server's default. */
  readonly secretId?: string;
  readonly scope?: "project" | "server";
  readonly reason?: string;
  readonly at: number;
}

export interface AuditSink {
  record(e: GrantAudit): void;
}

/**
 * The audit row of a grant record: `value` is the key's scope (`project` or `server`), or
 * `local` for the local endpoint, never a key or an address.
 */
export function grantAuditRow(g: GrantAudit): { kind: "grant"; principal: { kind: "agent"; id: string }; outcome: "ok" | "denied"; details: Record<string, string> } {
  const value = g.scope ?? (g.provider === "local" ? "local" : undefined);
  return {
    kind: "grant",
    principal: { kind: "agent", id: g.sessionId },
    outcome: g.outcome === "granted" ? "ok" : "denied",
    details: { projectId: g.projectId, credentialId: g.sessionId, ...(g.reason === undefined ? {} : { reason: g.reason }), ...(value === undefined ? {} : { value }) },
  };
}

export interface RunningSessions {
  isRunning(sessionId: string): boolean;
}

const REDACTED = "[redacted]";

/** Whether a built-in session of a project can get a model call, and on what basis. */
export interface GatewayStatus {
  readonly ready: boolean;
  /** `userKey`: a key a person pasted; `managed`: the hosted service's credits; `none`: neither. */
  readonly basis: "userKey" | "managed" | "none";
  /** With `userKey`: whether the project's own key or the server's default is used. */
  readonly scope?: "project" | "server";
}

export interface GatewayContext {
  readonly projectId: string;
  readonly sessionId: string;
  readonly preset: Preset;
}

/** One session's model client: `ModelClient.stream` with the credential supplied inside. */
export interface SessionModelClient {
  stream(req: ModelRequest, signal?: AbortSignal): AsyncIterable<ModelStreamEvent>;
}

export interface ModelGateway {
  /** For the start check (and, under managed credits, what `agent.providers` reports). */
  status(projectId: string): GatewayStatus;
  /** The session's client; throws a `FinError` when none can be made (no local endpoint). */
  client(ctx: GatewayContext): SessionModelClient;
  /** The session ended: its first grant is forgotten, so the next session with the id is audited again. */
  forget(sessionId: string): void;
}

export class LocalModelGateway implements ModelGateway {
  private readonly granted = new Set<string>();
  /** Sessions whose first local request was audited (#332). */
  private readonly localUsed = new Set<string>();
  private readonly store: SecretStore | undefined;
  private readonly sessions: RunningSessions;
  private readonly audit: AuditSink;
  private readonly clock: Clock;
  private readonly clients: (preset: Preset) => ModelClient;

  /** `store` undefined: no key store on this host (every `openrouter` attempt is `PROVIDER_AUTH`). */
  constructor(store: SecretStore | undefined, sessions: RunningSessions, audit: AuditSink, clock: Clock, clients: (preset: Preset) => ModelClient) {
    this.store = store;
    this.sessions = sessions;
    this.audit = audit;
    this.clock = clock;
    this.clients = clients;
  }

  status(projectId: string): GatewayStatus {
    // A store that cannot be read is no key here (the start check's `PROVIDER_AUTH`); an attempt
    // still reports the store's own error.
    let entry: { scope: "project" | "server" } | undefined;
    try {
      entry = this.pick(projectId);
    } catch {
      entry = undefined;
    }
    return entry === undefined ? { ready: false, basis: "none" } : { ready: true, basis: "userKey", scope: entry.scope };
  }

  client(ctx: GatewayContext): SessionModelClient {
    const c = this.clients(ctx.preset);
    // A request cancelled before it is sent is no use (the transport still asks for its key).
    if (ctx.preset === "local") return { stream: (req, signal) => c.stream(req, (f) => (signal?.aborted === true ? undefined : this.localUse(ctx), f("")), signal) };
    return { stream: (req, signal) => c.stream(req, (f) => this.withKey(ctx.projectId, ctx.sessionId, f), signal) };
  }

  /**
   * Calls `f` with the OpenRouter key for one attempt (the `openrouter` client's key source). `PROVIDER_AUTH` when the session is not
   * running or no key is set. An error from `f` that quotes the key is rethrown with the key
   * replaced.
   */
  async withKey<A>(projectId: string, sessionId: string, f: (key: string) => Promise<A>): Promise<A> {
    const base = { kind: "grant" as const, provider: "openrouter" as const, sessionId, projectId };
    if (!this.sessions.isRunning(sessionId)) {
      this.audit.record({ ...base, outcome: "denied", reason: "sessionNotRunning", at: this.clock.now() });
      throw finError("PROVIDER_AUTH", "the session is not running, so it gets no model key", { sessionId }, "resume the session");
    }
    const entry = this.pick(projectId);
    if (entry === undefined) {
      this.audit.record({ ...base, outcome: "denied", reason: "noKey", at: this.clock.now() });
      throw finError(
        "PROVIDER_AUTH",
        "no OpenRouter key is set for this project or the server",
        { provider: "openrouter" },
        "a person sets one with `finisherd provider key set openrouter` (the key on stdin)",
      );
    }
    const buf = this.store!.reveal(entry.id);
    try {
      if (!this.granted.has(sessionId)) {
        this.granted.add(sessionId);
        this.audit.record({ ...base, outcome: "granted", secretId: entry.id, scope: entry.scope, at: this.clock.now() });
      }
      const key = buf.toString("latin1");
      try {
        return await f(key);
      } catch (e) {
        throw scrubbed(e, key);
      }
    } finally {
      buf.fill(0);
    }
  }

  forget(sessionId: string): void {
    this.granted.delete(sessionId);
    this.localUsed.delete(sessionId);
  }

  /** A session's first local request is audited like a grant: `local`, no key, no address. */
  private localUse(ctx: GatewayContext): void {
    if (this.localUsed.has(ctx.sessionId)) return;
    this.localUsed.add(ctx.sessionId);
    this.audit.record({ kind: "grant", outcome: "granted", provider: "local", sessionId: ctx.sessionId, projectId: ctx.projectId, at: this.clock.now() });
  }

  private pick(projectId: string): { id: string; scope: "project" | "server" } | undefined {
    if (this.store === undefined) return undefined;
    const keys = this.store.list().filter((m) => m.provider === "openrouter");
    const own = keys.find((m) => m.projectId === projectId);
    if (own) return { id: own.id, scope: "project" };
    const server = keys.find((m) => m.projectId === undefined);
    return server ? { id: server.id, scope: "server" } : undefined;
  }
}

/**
 * `e`, or when it quotes `key` anywhere (message, stack, fields, the `cause` chain), a new
 * error in its place:
 * a `FinError` keeps its code and fix with the key replaced in the message and the details
 * dropped; anything else becomes `PROVIDER_PROTOCOL` with a cleaned message.
 */
function scrubbed(e: unknown, key: string): unknown {
  const quotes = (v: unknown): boolean => {
    if (typeof v === "string") return v.includes(key);
    try {
      return JSON.stringify(v)?.includes(key) ?? false;
    } catch {
      return true;
    }
  };
  /** Whether `x` or anything on its `cause` chain quotes the key (`cause` is not enumerable). */
  const leaks = (x: unknown, depth: number): boolean => {
    if (depth > 8) return true;
    if (!(x instanceof Error)) return quotes(x);
    if (quotes(x.message) || quotes(x.stack) || quotes({ ...x })) return true;
    return x.cause !== undefined && leaks(x.cause, depth + 1);
  };
  if (!leaks(e, 0)) return e;
  const err = e instanceof Error ? e : undefined;
  // The replacement has no cause: the chain that quoted the key is dropped whole.
  const message = (err?.message ?? String(e)).split(key).join(REDACTED);
  if (e instanceof FinError) {
    return new FinError({ code: e.code, message, details: {}, ...(e.fix === undefined ? {} : { fix: e.fix }) });
  }
  return finError("PROVIDER_PROTOCOL", message, {});
}

/** A gateway over fixed clients and one key (tests, and a host with a single known credential). */
export function fixedGateway(clients: (preset: Preset) => ModelClient, key = ""): ModelGateway {
  return {
    status: () => ({ ready: true, basis: "userKey", scope: "server" }),
    client: (ctx) => {
      const c = clients(ctx.preset);
      return { stream: (req, signal) => c.stream(req, (f) => f(ctx.preset === "local" ? "" : key), signal) };
    },
    forget: () => {},
  };
}
