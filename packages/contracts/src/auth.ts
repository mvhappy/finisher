// Principals and the handshake (spec §3.2, §4.2; plan 5A Decisions 6–9). Nonces and MACs are
// base64url without padding on the wire; keys never are.
import { Schema } from "effect";
import { AuditEntrySchema, AuditKindSchema } from "./audit.ts";
import { EnvStateSchema, type ProtocolRange, ProtocolRangeSchema, RouteSchema } from "./devices.ts";
import { HookEvent, HookLayer } from "./hooks.ts";
import { SubjectIdSchema } from "./principal-is.ts";
import { HUMAN_ONLY, SCOPES, type Scope, ScopeSchema } from "./scope-names.ts";
import { wildcardList } from "./wire-shapes.ts";

export const PrincipalKind = Schema.Literals(["anonymous", "local", "console", "device", "agent", "mcp", "plugin"]);
export type PrincipalKind = typeof PrincipalKind.Type;

/** The kinds that may carry a `subject` (arch D53): a person's. */
const SUBJECT_KINDS: ReadonlySet<PrincipalKind> = new Set<PrincipalKind>(["local", "console", "device"]);

const PrincipalFields = Schema.Struct({
  kind: PrincipalKind,
  id: Schema.String,
  scopes: Schema.Array(ScopeSchema),
  /** `"*"` (every one) or a list of ids; on the wire always a list, `["*"]` for every one (#571). */
  projects: wildcardList("*"),
  branches: wildcardList("*"),
  human: Schema.Boolean,
  /**
   * The person this principal is (arch D53): set on person principals only (`local`, `console`,
   * `device`), never on an agent, MCP or plugin one. Ask `principal-is.ts`, not `kind`.
   */
  subject: Schema.optionalKey(SubjectIdSchema),
});

/**
 * A principal; a `subject` on a kind that is no person's is refused, so `isPerson` cannot be
 * fooled. On the wire it is `subjectId` (#571: `subject` is what a review or approval is about).
 */
export const PrincipalSchema = PrincipalFields.check(
  Schema.makeFilter((p: typeof PrincipalFields.Type) => p.subject === undefined || SUBJECT_KINDS.has(p.kind), { // kind-check: the schema rule of who carries a subject
    expected: "a subject on a person's principal only (local, console, device)",
  }),
).pipe(Schema.encodeKeys({ subject: "subjectId" }));
export type Principal = typeof PrincipalSchema.Type;

/**
 * The credential a hello names: `local` (`fin`, `<server-data>/auth/local.key`), `console`
 * (`finisherd <command>`, `console.key`), or an `agent`/`mcp` credential by id (its key is
 * derived from `credential.master`).
 */
export const CredentialRefSchema = Schema.Union([
  Schema.Struct({ kind: Schema.Literals(["local", "console"]) }),
  Schema.Struct({ kind: Schema.Literals(["agent", "mcp"]), id: Schema.String }),
]);
export type CredentialRef = typeof CredentialRefSchema.Type;

/**
 * The oldest client protocol this server speaks (arch D39); the newest is `PROTOCOL_VERSION`
 * (`index.ts`, not imported here: `index → rpc → auth` would be a cycle).
 */
export const PROTOCOL_MIN = 2;


/**
 * What a hello without `protocol` speaks: every client before arch D39 spoke exactly 2. A
 * constant, so that a later bump does not reinterpret those clients.
 */
export const HELLO_DEFAULT_PROTOCOL: ProtocolRange = { min: 2, max: 2 };

/**
 * The highest version in both ranges (`client` absent: `HELLO_DEFAULT_PROTOCOL`), or
 * `undefined` when they do not meet (an inverted range meets nothing). Only a breaking step
 * bumps the protocol; additive ones (a new RPC, an optional field, a new union or enum member)
 * do not, and every reader skips stream members it does not know (arch D39).
 */
export function negotiateProtocol(server: ProtocolRange, client: ProtocolRange | undefined): number | undefined {
  const c = client ?? HELLO_DEFAULT_PROTOCOL;
  const top = Math.min(server.max, c.max);
  return top >= Math.max(server.min, c.min) ? top : undefined;
}

/** Longest list a client's `ui` names: room for every kind and gesture a later host adds. */
const CLIENT_UI_MAX = 64;
const clientUiList = Schema.Array(Schema.String.check(Schema.isMaxLength(64))).check(Schema.isMaxLength(CLIENT_UI_MAX));

/**
 * What a client renders (fc §3.14 "Clients declare what they render", §5.10; plan 8K Task 7):
 * the UI surface kinds it shows (`ui.surfaces`, `ui.tools`, …) and the tool gestures it draws
 * (`point drag rect path range pick`). `plugin.ui.contributions` on the connection serves only
 * those and says what it skipped. A hello without it is answered as the console's set: every
 * served `ui.*` kind and every gesture. A name this server does not know is ignored, so a newer
 * client's list reads here.
 */
export const ClientUiSchema = Schema.Struct({ surfaces: clientUiList, gestures: clientUiList });
export type ClientUi = typeof ClientUiSchema.Type;

/**
 * `server.hello` (Decision 8). Without `clientNonce` it is protocol 1's hello. With one, the
 * answer carries `envId`, the canonical `endpoint`, a `serverNonce` and, when the named
 * credential is live and `env`/`endpoint` (if sent) are this server's, the `proof`.
 * `credential` defaults to `{kind: "local"}`. `protocol` is the client's range (arch D39;
 * absent: `HELLO_DEFAULT_PROTOCOL`), and `protocolVersion` answers the highest version both
 * speak. When there is none, the answer is `protocolVersion` (the server's newest) and the
 * server's `protocol` without the handshake fields, and `auth.prove` on that connection fails
 * `PROTOCOL_MISMATCH`: a client checks the version before the proof, so even one without a
 * range says "update needed" rather than distrusting the server. `ui` is what the client renders
 * (`ClientUiSchema`); a later hello on the connection replaces it.
 */
export const ServerHelloPayload = Schema.Struct({
  clientNonce: Schema.optional(Schema.String),
  env: Schema.optional(Schema.String),
  endpoint: Schema.optional(Schema.String),
  credential: Schema.optional(CredentialRefSchema),
  protocol: Schema.optional(ProtocolRangeSchema),
  ui: Schema.optional(ClientUiSchema),
});
export const ServerHelloSuccess = Schema.Struct({
  protocolVersion: Schema.Number,
  protocol: Schema.optional(ProtocolRangeSchema),
  serverVersion: Schema.String,
  capabilities: Schema.Array(Schema.String),
  envId: Schema.optional(Schema.String),
  endpoint: Schema.optional(Schema.String),
  serverNonce: Schema.optional(Schema.String),
  proof: Schema.optional(Schema.String),
});

/** `auth.prove {mac}` (Decision 9): binds the hello's credential to the connection. */
export const AuthProvePayload = Schema.Struct({ mac: Schema.String });
export const AuthProveSuccess = Schema.Struct({ principal: PrincipalSchema });

/** The longest and the default life of a WebSocket ticket, in seconds (Decision 23). */
export const TICKET_MAX_TTL_S = 60;
export const TICKET_DEFAULT_TTL_S = 30;

/**
 * `auth.ticket {ttlS?}` (spec §4.3, Decision 23): a one-time ticket for one WebSocket upgrade,
 * bound to the caller's principal. `ttlS` is capped at 60; `expiresAt` is in ms since the epoch.
 */
export const AuthTicketPayload = Schema.Struct({ ttlS: Schema.optional(Schema.Number) });
export const AuthTicketSuccess = Schema.Struct({ ticket: Schema.String, expiresAt: Schema.Number });
/** `auth.whoami`: the principal this connection runs as. */
/**
 * `defaultBranch`: an agent session's own default branch (sub-project 7A Decision 14a; its root,
 * or a `fin try` it made the default), which `fin` writes when no `--branch` is given; absent
 * for every other principal. `author`: the author the server stamps on this caller's records
 * (every credential principal: `agent`, `mcp`, `device`, `plugin`; an agent session's
 * `agent:<role>:<session>`), so `fin` can tell its own keyed record from another's (D3, #339);
 * absent for a principal whose records carry the author it sends.
 */
export const AuthWhoamiSuccess = Schema.Struct({ principal: PrincipalSchema, defaultBranch: Schema.optionalKey(Schema.String), author: Schema.optionalKey(Schema.String) });

/** How long a console challenge stays valid, in seconds (Decision 30). */
export const CHALLENGE_TTL_S = 60;

/**
 * The challenge code of a mutating human-only RPC from a `console` principal (Decision
 * 30): the code `console.challenge` issued to the same connection, which the console sends
 * itself once the person has confirmed (owner decision of 2026-11-08).
 * Single use; ignored for every other principal.
 */
export const ChallengeField = Schema.optional(Schema.String);

/**
 * `console.challenge {}` (console principals only): a fresh 6-character Crockford code,
 * valid for 60 s on this connection only; `expiresAt` in ms since the epoch.
 */
export const ConsoleChallengeSuccess = Schema.Struct({ code: Schema.String, expiresAt: Schema.Number });

/**
 * `server.status {}` (spec §4.8; `server.read`): the server's version, protocol and
 * environment, its listeners, live connections per principal kind, whether the journal
 * records, audit writes that failed since start, what the job host enforces (5C-2: `jobs.caps`,
 * `JobEngine.workers().caps`) and standing warnings (`{code, …}`; `SANDBOX_DISABLED` while job
 * workers run unconfined). On the wire (#571: one type per key) the protocol is
 * `protocolVersion`, the environment `envInfo`, the job host `jobHost`, the hook counts
 * `hookStats` (per event `byEvent`, counts `<name>Total`).
 */
export const JobHostProfileState = Schema.Literals(["enforced", "disabled", "unavailable"]);
export const JobHostCapsSchema = Schema.Struct({
  killTree: Schema.String,
  watchdog: Schema.Boolean,
  cgroupMemory: Schema.Boolean,
  leafLimits: Schema.Boolean,
  sandbox: Schema.String,
  sandboxed: Schema.Boolean,
  /** Per sandbox profile: `enforced`, `disabled` (runs unconfined) or `unavailable` (refused); plan 7C Task 7. */
  profiles: Schema.Struct({ worker: JobHostProfileState, plugin: JobHostProfileState }),
  /** Warm workers can be granted per job (plan 7C Task 12). */
  perJobGrants: Schema.Boolean,
});
export const ServerStatusSuccess = Schema.Struct({
  version: Schema.String,
  protocol: Schema.Number,
  envId: Schema.String,
  /** 5B: the environment's state, its identity pin and its routes. */
  env: Schema.optional(Schema.Struct({ state: EnvStateSchema, spki: Schema.String, routes: Schema.Array(RouteSchema) })),
  pid: Schema.Number,
  /** 5B: the remote listener is `wss`, with its pin, its certificate mode and where its config came from. */
  listeners: Schema.Array(
    Schema.Struct({
      transport: Schema.Literals(["socket", "pipe", "ws", "wss", "agentTcp"]),
      endpoint: Schema.String,
      spki: Schema.optional(Schema.String),
      mode: Schema.optional(Schema.Literals(["selfSigned", "files"])),
      source: Schema.optional(Schema.Literals(["env", "settings", "test"])),
    }),
  ),
  connections: Schema.Record(Schema.String, Schema.Number),
  journal: Schema.Struct({ enabled: Schema.Boolean }),
  auditFailures: Schema.Number,
  jobs: Schema.Struct({ caps: JobHostCapsSchema }),
  /** 7F: hook runs per event since start, events dropped from the full observe queue, layers that cannot be read. */
  hooks: Schema.optional(
    Schema.Struct({
      events: Schema.Record(
        HookEvent,
        Schema.Struct({ runs: Schema.Number, blocks: Schema.Number, timeouts: Schema.Number, failures: Schema.Number }).pipe(
          Schema.encodeKeys({ runs: "runsTotal", blocks: "blocksTotal", timeouts: "timeoutsTotal", failures: "failuresTotal" }),
        ),
      ),
      dropped: Schema.Number,
      unreadable: Schema.Array(HookLayer),
    }).pipe(Schema.encodeKeys({ events: "byEvent", dropped: "droppedTotal" })),
  ),
  /** Standing warnings, the one warning shape (#571). */
  warnings: Schema.Array(
    Schema.Struct({
      code: Schema.String,
      message: Schema.String,
      details: Schema.optionalKey(Schema.Record(Schema.String, Schema.Unknown)),
      fix: Schema.optionalKey(Schema.String),
    }),
  ),
}).pipe(Schema.encodeKeys({ protocol: "protocolVersion", env: "envInfo", jobs: "jobHost", hooks: "hookStats" }));

/**
 * `server.stop {challenge?}` (`auth.admin`; a service command, spec §4.7): answers, then stops
 * gracefully. The console needs no code; a paired device sends its connection's (5B).
 */
export const ServerStopPayload = Schema.Struct({ challenge: ChallengeField });
export const ServerStopSuccess = Schema.Struct({ stopping: Schema.Literal(true) });

/** At most this many audit entries per `auth.audit.list` page. */
export const AUDIT_PAGE_MAX = 1000;

/**
 * `auth.audit.list` (`auth.admin`, read-only): newest first; `since` in ms since the epoch;
 * `cursor`: a page's `next`; `limit` 1–1000 (default 100).
 */
export const AuditListPayload = Schema.Struct({
  since: Schema.optional(Schema.Number),
  kind: Schema.optional(AuditKindSchema),
  cursor: Schema.optional(Schema.String),
  limit: Schema.optional(Schema.Number),
});
export const AuditListSuccess = Schema.Struct({ entries: Schema.Array(AuditEntrySchema), next: Schema.optional(Schema.String) });

/**
 * `auth.audit.purge` (`auth.admin`, confirmed): every entry (`all: true`) or those before
 * `before` (ms since the epoch), exactly one of the two. The purge itself is audited
 * (`audit.purge {reason: all|before, count}`) after it, so the log never ends empty.
 */
export const AuditPurgePayload = Schema.Struct({
  all: Schema.optional(Schema.Boolean),
  before: Schema.optional(Schema.Number),
  challenge: ChallengeField,
});
/** How many entries were removed (#571: a count is `<list>Total`). */
export const AuditPurgeSuccess = Schema.Struct({ removedTotal: Schema.Number });

/**
 * The WebSocket subprotocols (spec §4.3): a client offers one `finisher.v<n>` per version of its
 * range and one `finisher.ticket.<ticket>`; the server answers the highest version it speaks
 * (arch D39), or 426 with its range.
 */
export const WS_PROTOCOL_PREFIX = "finisher.v";
export const WS_TICKET_PREFIX = "finisher.ticket.";

/** The RPCs a connection may call before it proves (spec §4.2). */
export const PUBLIC_RPCS: ReadonlySet<string> = new Set(["server.hello", "auth.prove"]);

/**
 * A kind's default scopes (Decision 20): `console` every scope; `local` every scope but the
 * human-only ones; `agent`/`mcp` none by default (their credential lists them); `anonymous` only
 * `public`. A `device` (5B Decision 3) is the owner: every scope. `plugin` (8) holds none yet.
 */
export function defaultScopes(kind: PrincipalKind): ReadonlyArray<Scope> {
  switch (kind) {
    case "console":
    case "device":
      return SCOPES;
    case "local":
      return SCOPES.filter((s) => !HUMAN_ONLY.has(s));
    case "anonymous":
      return ["public"];
    default:
      return [];
  }
}
