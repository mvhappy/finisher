// Connections and their principals (spec §4.3, plan 5A Decision 12).
//
// What Effect 4.0.6's `effect/rpc` gives (read in `RpcServer.ts`, Task 3 Step 1):
// - **Connection id:** a server `Protocol` numbers its connections (`clientId`, a counter per
//   protocol instance, so per transport here) and passes it with every message to the server
//   loop (`run((clientId, message) => …)`). Handlers see it as `options.client.id` (an
//   `Rpc.ServerClient`), beside `options.requestId`, `options.headers` (a lower-cased record)
//   and `options.rpc`. Ids are only unique within one transport: `Connections` is per transport.
// - **Disconnects:** the protocol offers the id to its `disconnects` queue when a socket closes;
//   `RpcServer.make` takes it and interrupts that client's fibers. Nothing else is told, so
//   finisherd's own protocol (`protocol.ts`) drops the connection here before offering the id.
// - **Decoding:** `RpcServer.make` decodes a request's payload with the RPC's schema and, on a
//   failure or an unknown tag, answers with an `Exit` whose cause is a `Die` (a defect); bad
//   JSON from `makeSocketProtocol` becomes a `Defect` frame. finisherd's protocol checks the
//   frame, the tag and the payload first and answers `INVALID_REQUEST` itself (Decision 13), so
//   no handler sees an undecoded payload and no defect frame is sent for a client's mistake.
// - **Closing:** `Protocol.end` is a no-op for sockets and `RpcServer.disconnect` only
//   interrupts fibers; closing the socket ends the protocol's per-socket scope, so the link
//   `protocol.ts` registers here closes it.
import type { AgentMatch, Lineage, UnverifiedPeer } from "./agent/cli-lineage.ts";
import { type ClientUi, type FinError, isDevice, isProved, isRevocable, type ProtocolRange } from "@finisher/contracts";
import { Context } from "effect";
import { ANONYMOUS, type Principal } from "./principal.ts";

/** `agentTcp`: the Linux agent listener on loopback TCP (plan 7C Task 6, `agent/listener.ts`). */
export type Transport = "socket" | "pipe" | "ws" | "wss" | "agentTcp";

/**
 * A listener's own rules (the agent listener's, plan 7C Decision 13): which proved principals it
 * serves (checked after the proof, `handshake.ts`), how long a connection may stay unproved, and
 * how many may be open at once. Timers are injected (tests).
 */
export interface ListenerRules {
  readonly admits: (p: Principal) => boolean;
  readonly handshakeTimeoutMs: number;
  /** Open connections at once, proved or not. */
  readonly maxConnections: number;
  /**
   * Unproved connections at once (≤ `maxConnections`): loopback TCP is open to every local user,
   * so one that holds unproved connections cannot fill the slots proved agents need.
   */
  readonly maxUnproved: number;
  /** A connection was refused at a cap (for a rate-limited log line). */
  readonly onRefused?: (cap: "connections" | "unproved") => void;
  readonly timers?: { readonly set: (f: () => void, ms: number) => unknown; readonly clear: (h: unknown) => void };
}

export type CredentialRef = { kind: "local" | "console" } | { kind: "agent" | "mcp"; id: string };

/** The hello a connection's next `auth.prove` answers (consumed by that prove). */
export interface Hello {
  readonly clientNonce: Buffer;
  readonly serverNonce: Buffer;
  readonly credential: CredentialRef;
  /** The MAC a correct `auth.prove` carries; absent when the hello gave no proof. */
  readonly expected?: Buffer;
}

export interface Connection {
  readonly clientId: number;
  readonly transport: Transport;
  readonly openedAt: number;
  principal: Principal;
  hello?: Hello | undefined;
  /** What the client renders, from its last hello (`ServerHelloPayload.ui`; 8K Task 7): `plugin.ui.contributions` serves only that. */
  ui?: ClientUi | undefined;
  /** Set by a hello whose protocol range did not meet the server's: the next prove fails (arch D39). */
  mismatch?: { readonly serverRange: ProtocolRange; readonly clientRange: ProtocolRange } | undefined;
  failures: number;
  /** As the audit shows it (`pid`, `sid`): its start is kept apart, in `peerStart`. */
  peer?: Peer;
  /** The peer's start pinned at accept (`Peer.start`); `null` when none could be read then. */
  peerStart?: string | null;
  /** The session the peer process was last matched to (`agentOriginOf`). */
  agentMatch?: AgentMatch | undefined;
}

/** Where a request came from, as `agentOriginOf` tells (AM-Q6): a session's CLI's process, or a peer it cannot clear. */
export type AgentOrigin = { readonly session: string } | UnverifiedPeer;

/** The transports whose connections have a peer process (a WebSocket's ticket is checked at the mint). */
const LOCAL = new Set<string>(["socket", "pipe"]);

/** Who is at the other end, as the OS reports it (the native pipe listener, Task 11; the Unix socket's peer credentials, AM-Q6). */
export interface Peer {
  readonly pid?: number;
  readonly sid?: string;
  /** When the peer process started, read at accept (fin-node's `processStartTime`; AM-Q6). */
  readonly start?: string;
  /**
   * The kernel reported pid 0 for a Unix socket's peer: a Linux peer whose pid is invisible from
   * `finisherd`'s PID namespace, so it has no pid here (`transport.ts`, #252).
   */
  readonly otherNamespace?: true;
}

/** What the protocol lets this module do to a live connection. */
export interface Link {
  /** Closes the connection now. */
  close(): void;
  /** Closes it once the reply being written now has been sent. */
  closeAfterReply(): void;
  /** Answers every open request with `error`, then closes. */
  terminate(error: FinError): void;
  /**
   * Runs `f` once a reply has been sent: the next one of any request (`server.stop`), or with
   * `requestId` only that request's own (review of CTRL-3: another request's reply on the same
   * connection must not run it early).
   */
  afterReply?(f: () => void, requestId?: string): void;
}

/** `<kind>:<id>` of a principal (revocation is by credential). */
const credentialKey = (p: { readonly kind: string; readonly id: string }) => `${p.kind}:${p.id}`;

/** The connections of one transport, by Effect RPC client id. */
export class Connections {
  readonly #byId = new Map<number, Connection>();
  readonly #links = new Map<number, Link>();
  /** Handshake timers of unproved connections (`ListenerRules`). */
  readonly #timers = new Map<number, unknown>();
  /** Whether a principal's credential was revoked (`ConnectionRegistry.add` sets it). */
  #revoked: (p: Principal) => boolean = () => false;
  /** Which sessions' CLI processes a peer descends from (AM-Q6). */
  #lineage: Lineage | undefined;
  /** Who hears a connection close (`onClose`). */
  readonly #onClose = new Set<(clientId: number) => void>();

  /** `initial`: the principal a new connection carries unless `attach` names one (`anonymous`). */
  readonly transport: Transport;
  readonly endpoint: () => string;
  private readonly initial: Principal;
  private readonly now: () => number;
  private readonly rules: ListenerRules | undefined;

  constructor(transport: Transport, endpoint: () => string, initial: Principal = ANONYMOUS, now: () => number = Date.now, rules?: ListenerRules) {
    this.transport = transport;
    this.endpoint = endpoint;
    this.initial = initial;
    this.now = now;
    this.rules = rules;
  }

  /** Whether this transport serves `p` once proved (every principal, unless its rules say). */
  admits(p: Principal): boolean {
    return this.rules === undefined || this.rules.admits(p);
  }

  /**
   * The live connection with this id. Only `attach` creates one: an id that is unknown or
   * already closed is `undefined` and stays unknown (it is never brought back to life).
   */
  get(clientId: number): Connection | undefined {
    return this.#byId.get(clientId);
  }

  has(clientId: number): boolean {
    return this.#byId.has(clientId);
  }

  /**
   * Registers the protocol's handle on a new connection (`protocol.ts`). `principal`: what it
   * already proved before its first frame (a WebSocket's ticket, `upgrade.ts`).
   */
  attach(clientId: number, link: Link, principal: Principal = this.initial, peer?: Peer): Connection {
    const { start, ...shown } = peer ?? {};
    const pinned = peer === undefined ? {} : { peer: shown, peerStart: start ?? null };
    const c: Connection = { clientId, transport: this.transport, openedAt: this.now(), principal, failures: 0, ...pinned };
    const rules = this.rules;
    const full =
      rules === undefined
        ? undefined
        : this.#byId.size >= rules.maxConnections
          ? ("connections" as const)
          : !isProved(principal) && this.#unproved() >= rules.maxUnproved
            ? ("unproved" as const)
            : undefined;
    if (full !== undefined) {
      // Over a cap: not registered, closed at once.
      c.principal = ANONYMOUS;
      link.close();
      rules?.onRefused?.(full);
      return c;
    }
    this.#byId.set(clientId, c);
    this.#links.set(clientId, link);
    if (rules !== undefined) {
      const timers = rules.timers ?? { set: (f: () => void, ms: number) => setTimeout(f, ms).unref(), clear: (h: unknown) => clearTimeout(h as NodeJS.Timeout) };
      this.#timers.set(
        clientId,
        timers.set(() => {
          this.#timers.delete(clientId);
          if (this.#byId.get(clientId) === c && !isProved(c.principal)) link.close();
        }, rules.handshakeTimeoutMs),
      );
    }
    // A ticket taken before its credential was revoked must not bring a connection in after
    // the revocation swept the live ones (review of Task 7, M3).
    if (this.#revoked(principal)) {
      c.principal = ANONYMOUS;
      link.close();
    }
    return c;
  }

  /** Live connections that have not proved a credential. */
  #unproved(): number {
    let n = 0;
    for (const c of this.#byId.values()) if (!isProved(c.principal)) n++;
    return n;
  }

  /** Sets how this transport learns of revoked credentials (`ConnectionRegistry`). */
  useRevocations(revoked: (p: Principal) => boolean): void {
    this.#revoked = revoked;
  }

  /** Sets how this transport tells an agent's process (`ConnectionRegistry.useLineage`). */
  useLineage(l: Lineage | undefined): void {
    this.#lineage = l;
  }

  /**
   * Where this connection's requests come from (Task AM-Q6): the session whose CLI process its
   * peer process descends from (one parent walk, the match kept on the connection while the
   * session's record lives), or a peer that cannot be cleared: gone or replaced since accept,
   * a walk that ran out (review B1, B2), or no peer at all on a local transport (should-fix 2),
   * told apart from a peer in another PID namespace (#252). A WebSocket has no peer process (its
   * ticket was refused at the mint): none.
   */
  agentOriginOf(clientId: number): AgentOrigin | undefined {
    const c = this.#byId.get(clientId);
    if (c === undefined || this.#lineage === undefined) return undefined;
    const pid = c.peer?.pid;
    if (pid === undefined) return LOCAL.has(this.transport) ? { unverified: c.peer?.otherNamespace === true ? "otherNamespace" : "noPeer" } : undefined;
    if (c.agentMatch !== undefined && this.#lineage.lives(c.agentMatch)) return { session: c.agentMatch.session };
    const v = this.#lineage.match(pid, c.peerStart ?? null);
    c.agentMatch = v !== undefined && "session" in v ? v : undefined;
    return v === undefined ? undefined : "session" in v ? { session: v.session } : v;
  }

  /** Whether the connection proved a credential that has since been revoked. */
  revoked(clientId: number): boolean {
    const c = this.#byId.get(clientId);
    return c !== undefined && this.#revoked(c.principal);
  }

  /**
   * Calls `f` with each connection's id as it closes (the protocol's finaliser, which a revoked
   * credential's ending reaches too): the presence hub drops its states (arch D50).
   */
  onClose(f: (clientId: number) => void): void {
    this.#onClose.add(f);
  }

  /** Drops the connection (on disconnect). */
  close(clientId: number): void {
    for (const f of this.#onClose) f(clientId);
    this.#byId.delete(clientId);
    this.#links.delete(clientId);
    const t = this.#timers.get(clientId);
    if (t !== undefined) {
      (this.rules?.timers?.clear ?? ((h: unknown) => clearTimeout(h as NodeJS.Timeout)))(t);
      this.#timers.delete(clientId);
    }
  }

  /** The protocol's handle on a live connection. */
  link(clientId: number): Link | undefined {
    return this.#links.get(clientId);
  }

  /** Ends every connection `pred` selects, answering its open requests with `error`. */
  closeWhere(pred: (c: Connection) => boolean, error: FinError): number {
    let n = 0;
    for (const c of [...this.#byId.values()]) {
      if (!pred(c)) continue;
      n++;
      this.#links.get(c.clientId)?.terminate(error);
    }
    return n;
  }

  /** Live connections by principal kind. */
  count(): Record<string, number> {
    const out: Record<string, number> = {};
    for (const c of this.#byId.values()) out[c.principal.kind] = (out[c.principal.kind] ?? 0) + 1;
    return out;
  }

  /**
   * The principal a request of this connection runs as: `anonymous` until it proves (Decision 9;
   * Task 3 ran unproved connections as `local`, audited once as `auth.legacy`, until `fin`
   * proved), and `anonymous` for an id that is not live (fail closed).
   */
  principalOf(clientId: number): Principal {
    const p = this.#byId.get(clientId)?.principal ?? ANONYMOUS;
    // Re-checked on every request: a revoked credential runs nothing more (M3).
    return this.#revoked(p) ? ANONYMOUS : p;
  }
}

/** Every transport's connections, for status counts and revocation. */
export class ConnectionRegistry {
  readonly #all: Connections[] = [];
  /**
   * Credentials revoked while this server runs (`<kind>:<id>`), checked when a connection
   * registers and on every request; Task 9's store answers for earlier ones at the handshake.
   */
  readonly #revoked = new Set<string>();
  /** Whether an `agent`/`mcp` credential is still live in the store (Task 9: not expired). */
  #live: (p: Principal) => boolean = () => true;
  #lineage: Lineage | undefined;

  add(c: Connections): Connections {
    c.useLineage(this.#lineage);
    c.useRevocations(
      (p) =>
        isRevocable(p) && (this.#revoked.has(credentialKey(p)) || (!isDevice(p) && !this.#live(p))),
    );
    this.#all.push(c);
    return c;
  }

  /**
   * Sets how a request learns whether its `agent`/`mcp` credential is live (Task 9's store):
   * one that expired runs nothing more, before the sweep ends its connections.
   */
  useLiveness(live: (p: Principal) => boolean): void {
    this.#live = live;
  }

  /** Sets how every transport tells an agent's process (`agent/cli-lineage.ts`, Task AM-Q6). */
  useLineage(l: Lineage): void {
    this.#lineage = l;
    for (const c of this.#all) c.useLineage(l);
  }

  /** Marks a credential revoked for every transport, before its live connections are ended. */
  revoke(ref: { readonly kind: string; readonly id: string }): void {
    this.#revoked.add(credentialKey(ref));
  }

  closeWhere(pred: (c: Connection) => boolean, error: FinError): number {
    return this.#all.reduce((n, c) => n + c.closeWhere(pred, error), 0);
  }

  count(): Record<string, number> {
    const out: Record<string, number> = {};
    for (const c of this.#all) for (const [k, v] of Object.entries(c.count())) out[k] = (out[k] ?? 0) + v;
    return out;
  }
}

/** Every transport's connections (revocation reaches them all). */
export class ConnectionRegistryTag extends Context.Service<ConnectionRegistryTag, ConnectionRegistry>()("finisherd/ConnectionRegistry") {}

/** The peer of the connection being set up (provided per pipe connection, `pipe.ts`, and per Unix socket connection, `transport.ts`). */
export class ConnectionPeer extends Context.Service<ConnectionPeer, Peer>()("finisherd/ConnectionPeer") {}

/** The connections of the transport a handler serves (provided per transport, `transport.ts`). */
export class ConnectionsTag extends Context.Service<ConnectionsTag, Connections>()("finisherd/Connections") {}
