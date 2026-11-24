// `presence.subscribe` and `presence.update` (arch D50, #321; control-plane §9). The chain has
// checked scopes and reach: a drag (`state.drag`) took `project.write` and its branch passed the
// policy stage as a write target (agent branch limits, protected branches); a state without one
// is a read, allowed on any branch the caller may read, a protected one included.
//
// One hub per server (`hubOf`, keyed by the server's `ConnectionRegistry`, which every transport
// shares), so a WebSocket subscriber sees a socket client's state. Each transport tells the hub of
// its closed connections (`Connections.onClose`). Nothing here is stored or audited.
import type { FinError, PresenceItem, PresenceSender, PresenceState, PresenceUpdatePayload, PresenceUpdateSuccess, Principal } from "@finisher/contracts";
import { isAgentSession } from "@finisher/contracts";
import { Effect, Queue, Stream } from "effect";
import { chainOf } from "./chain/chain.ts";
import type { ConnectionRegistry, Connections } from "./connections.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";
import { PresenceHub } from "./presence.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;
type Options = { readonly client: { readonly id: number } };

const hubs = new WeakMap<ConnectionRegistry, PresenceHub>();

/** The server's one presence hub. */
export function hubOf(every: ConnectionRegistry): PresenceHub {
  let hub = hubs.get(every);
  if (hub === undefined) {
    hub = new PresenceHub();
    hubs.set(every, hub);
  }
  return hub;
}

/** Who sent a state: kind and id, and the person (arch D53) when the principal is one. */
export const senderOf = (p: Principal): PresenceSender => ({ kind: p.kind, id: p.id, ...(p.subject === undefined ? {} : { subject: p.subject }) });

export function presenceHandlers({
  guard,
  connections,
  every,
  projects,
}: {
  readonly guard: Guard;
  readonly connections: Connections;
  readonly every: ConnectionRegistry;
  readonly projects: { readonly resolveBranch: (projectId: string, ref: string) => Effect.Effect<string, FinError> };
}) {
  const hub = hubOf(every);
  const connKey = (clientId: number) => `${connections.transport}:${clientId}`;
  connections.onClose((id) => hub.closeConnection(connKey(id)));
  /**
   * Which branches a subscriber may read: every branch of a project it reaches with `project.read`
   * (the chain checked both). Reads are not limited by branch today (agent reach limits writes
   * only, `agent/reach.ts`); the hub asks per branch so a limit added later applies here too.
   */
  const sees = (_p: Principal) => (_branch: string) => true;
  return {
    "presence.subscribe": ({ projectId }: { projectId: string }, options: Options): Stream.Stream<PresenceItem, FinError> =>
      Stream.suspend(() => {
        const principal = chainOf(options)?.principal;
        if (principal === undefined) return Stream.die(new Error("presence.subscribe reached its handler without the chain"));
        let take: () => PresenceItem[] = () => [];
        // Ticks only (one at most is waiting): what is owed stays in the hub, one item per sender.
        const ticks = Stream.callback<null>(
          (queue) =>
            Effect.gen(function* () {
              const sub = hub.subscribe(projectId, sees(principal), () => void Queue.offerUnsafe(queue, null), connKey(options.client.id));
              take = () => sub.take();
              Queue.offerUnsafe(queue, null);
              yield* Effect.addFinalizer(() => Effect.sync(() => sub.close()));
            }),
          { bufferSize: 1, strategy: "sliding" },
        );
        return ticks.pipe(Stream.map(() => take()), Stream.flattenIterable);
      }),
    "presence.update": (payload: PresenceUpdatePayload, options: Options) =>
      guard(
        "presence.update",
        Effect.gen(function* () {
          const principal = chainOf(options)?.principal;
          if (principal === undefined) return yield* Effect.die(new Error("presence.update reached its handler without the chain"));
          // An agent's presence is the server's to author (plan Task 8).
          if (isAgentSession(principal)) return { accepted: false, reason: "serverAuthored" } satisfies PresenceUpdateSuccess;
          const branch = yield* projects.resolveBranch(payload.projectId, payload.branch);
          // `focus` is server-authored: a client's is dropped; a state of nothing else is refused
          // (dropping it would clear the sender instead).
          const { focus, ...state } = payload.state as PresenceState;
          if (focus !== undefined && Object.values(state).every((v) => v === undefined)) {
            return { accepted: false, reason: "serverAuthored" } satisfies PresenceUpdateSuccess;
          }
          return hub.update({ key: connKey(options.client.id), projectId: payload.projectId, sender: senderOf(principal), branch, state });
        }),
      ),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) =>
  handlersOf(presenceHandlers({ guard: ctx.guard, connections: ctx.connections, every: ctx.everyConnection, projects: ctx.registry }));
