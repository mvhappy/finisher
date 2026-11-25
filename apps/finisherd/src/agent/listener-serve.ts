// The agent listener's wiring into the server (plan 7C Task 6): loopback TCP for sandboxed
// `fin`, started on first need into the server's scope, so it stops with the server. The
// listener itself (its connections, rules and lazy start) is `listener.ts`.
import { type Context, Effect, Exit, Layer, Scope } from "effect";
import type { ConnectionRegistry, ListenerRules, Transport } from "../connections.ts";
import { serveRpc } from "../transport.ts";
import { type AgentListener, agentConnections, agentEndpoint, makeAgentListener, makeAgentTcpServer, rateLimited } from "./listener.ts";

/** What `serveRpc` needs: the context every transport's handlers are served with. */
type Served = ReturnType<typeof serveRpc> extends Layer.Layer<infer _A, infer _E, infer R> ? R : never;

export interface AgentListenerDeps {
  /** The connection registry the listener's `agentTcp` connections join. */
  readonly connections: ConnectionRegistry;
  /** Test overrides of the listener's rules. */
  readonly rules: Partial<Pick<ListenerRules, "handshakeTimeoutMs" | "maxConnections" | "maxUnproved">> | undefined;
  /** The context the other transports' handlers are served with. */
  readonly served: Context.Context<Served>;
  /** The server's listeners: the agent listener's endpoint joins them once it runs. */
  readonly listeners: Array<{ readonly transport: Transport; readonly endpoint: string }>;
  readonly warn: (message: string) => void;
}

/** The agent listener, bound to the calling server's scope; nothing listens before `ensure`. */
export const serveAgentListener = ({ connections, rules, served, listeners, warn }: AgentListenerDeps) =>
  Effect.gen(function* () {
    let endpoint = "";
    const agentTcp = connections.add(
      agentConnections(() => endpoint, { ...rules, onRefused: rateLimited(60_000, (n) => warn(`finisherd: agent listener: ${n} connection(s) refused at the cap since the last warning`)) }),
    );
    const serverScope = yield* Effect.scope;
    const runInServer = Effect.runPromiseWith(yield* Effect.context<never>());
    return makeAgentListener(() =>
      runInServer(
        Effect.gen(function* () {
          // A child of the server's scope: a start that fails part-way closes what it opened
          // (a bound port) instead of leaving it to the server's end.
          const scope = yield* Scope.fork(serverScope);
          const started = yield* Effect.exit(
            Effect.gen(function* () {
              const { server, port } = yield* Scope.provide(scope)(makeAgentTcpServer());
              yield* Layer.buildWithScope(serveRpc(server, agentTcp).pipe(Layer.provide(Layer.succeedContext(served))), scope);
              return agentEndpoint(port);
            }),
          );
          if (Exit.isFailure(started)) {
            yield* Scope.close(scope, started);
            return yield* Effect.failCause(started.cause);
          }
          endpoint = started.value;
          listeners.push({ transport: agentTcp.transport, endpoint });
          yield* Effect.logInfo(`finisherd agent listener: ${endpoint}`);
          return endpoint;
        }),
      ),
    ) satisfies AgentListener;
  });
