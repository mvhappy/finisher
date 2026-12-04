// The plugin UI calls' RPCs (plan 8K Task 9; first-class spec §5.9, §5.15): `plugin.ui.reveal`,
// `plugin.ui.subscribe` (a stream) and `plugin.ui.subscribe.update`, and the open of a reveal
// (`plugin.ui.render` with `reveal`, `rpc.ts`). The chain has checked `project.read` and resolved
// the project and branch; the subscription RPCs are people only (`RULE_WHO.people`, as the rule
// says; checked again here with the chain's answer), while anyone who reads the branch may ask
// its viewers to look. A reveal's arguments are checked for shape by `fin-plugin-api`'s own type
// (ids only: `INVALID_REQUEST {reason: revealArgs}`), and an agent's reveal is held to the plugin
// it was decided on (`egress-authorization.ts` `drift`: `CONFLICT {reason: pluginChanged}`).
// A connection is `<transport>:<client id>`: its subscriptions on a project are what `update`
// moves, its close ends them, and it holds at most `UI_STREAMS_PER_CONNECTION` (`INVALID_REQUEST
// {reason: tooManyStreams}` past them).
import { FinError, type Principal, RULE_WHO } from "@finisher/contracts";
import type { PluginUiRenderRequest, PluginUiRenderResult, PluginUiStreamItem, PluginUiSubscribeRequest, RevealArg } from "@finisher/core-types";
import { decodePluginCall } from "@finisher/fin-node";
import { Effect, Queue, Stream } from "effect";
import { authorizationIn, drift } from "../../agent/egress-authorization.ts";
import { wrongKind } from "../../chain/fixes.ts";
import type { Connections } from "../../connections.ts";
import { finError } from "../../errors.ts";
import { ANONYMOUS } from "../../principal.ts";
import type { UiService } from "./service.ts";
import { UI_STREAM_BUFFER, UI_STREAMS_PER_CONNECTION } from "./subscribe.ts";

/** A reveal's arguments: name → an id or ids (`fin_plugin_api` `RevealArgs`). */
type RevealArgs = Readonly<Record<string, RevealArg>>;

/** `plugin.ui.reveal`'s payload as the RPC decodes it (`PluginUiRevealPayload`). */
interface RevealPayload {
  readonly projectId: string;
  readonly branch: string;
  readonly plugin: string;
  readonly surface: string;
  readonly args?: Readonly<Record<string, string | readonly string[]>> | undefined;
}

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
type Options = { readonly client?: { readonly id: number } };

export interface UiCallHandlerDeps {
  readonly guard: Guard;
  readonly principalOf: (options: object) => Principal | undefined;
  /** `undefined`: this server runs no plugins (`PLUGIN_RUNTIME_UNAVAILABLE`). */
  readonly service: UiService | undefined;
  /** The transport's connections: a subscriber's principal now, and its close. */
  readonly connections: Connections;
}

const unavailable = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugins", {});

/** Transports whose closes the hubs hear (one listener per transport and service). */
const heard = new WeakMap<Connections, WeakSet<object>>();

export function uiCallHandlers(d: UiCallHandlerDeps) {
  const connOf = (options: object): string | undefined => {
    const id = (options as Options).client?.id;
    return id === undefined ? undefined : `${d.connections.transport}:${id}`;
  };
  const s = d.service;
  if (s !== undefined) {
    const seen = heard.get(d.connections) ?? new WeakSet<object>();
    heard.set(d.connections, seen);
    if (!seen.has(s)) {
      seen.add(s);
      d.connections.onClose((id) => s.hub.close(`${d.connections.transport}:${id}`));
    }
  }
  /** People only (module docs). */
  const person = (tag: string, options: object): Principal | FinError => {
    const p = d.principalOf(options);
    return p !== undefined && RULE_WHO.people.test(p) ? p : wrongKind(tag, p ?? ANONYMOUS, "people");
  };

  /** A reveal's arguments as `fin-plugin-api` decodes them. */
  const argsOf = (req: RevealPayload): RevealArgs | FinError => {
    const decoded = decodePluginCall("ui.reveal", { surface: req.surface, ...(req.args === undefined ? {} : { args: req.args }) });
    if (decoded.ok) return ((decoded.params as { args?: RevealArgs }).args ?? {}) as RevealArgs;
    return finError("INVALID_REQUEST", `a reveal's arguments are ids only${"error" in decoded ? `: ${decoded.error}` : ""}`, { reason: "revealArgs" });
  };

  return {
    "plugin.ui.reveal": (payload: RevealPayload, options: object): Effect.Effect<Record<string, never>, FinError> =>
      d.guard(
        "plugin.ui.reveal",
        Effect.gen(function* () {
          const p = d.principalOf(options);
          if (p === undefined) return yield* Effect.die(new Error("plugin.ui.reveal reached its handler without the chain"));
          if (s === undefined) return yield* Effect.fail(unavailable());
          const args = argsOf(payload);
          if (args instanceof FinError) return yield* Effect.fail(args);
          // An agent's reveal runs only as it was decided (M5): the same plugin version and grants.
          const row = s.installed(payload.plugin);
          const decided = authorizationIn(options);
          if (decided !== undefined) {
            const changed = drift(decided, { plugin: payload.plugin, version: row?.version ?? "", grants: s.grantsDigestOf(payload.plugin), entry: `reveal:${payload.surface}` });
            if (changed !== undefined) return yield* Effect.fail(changed);
          }
          return yield* s.notices.reveal({ principal: p }, { projectId: payload.projectId, branch: payload.branch, plugin: payload.plugin, surface: payload.surface, args, method: "plugin.ui.reveal" });
        }),
      ),
    "plugin.ui.subscribe": (payload: PluginUiSubscribeRequest, options: object): Stream.Stream<PluginUiStreamItem, FinError> =>
      Stream.suspend(() => {
        const p = person("plugin.ui.subscribe", options);
        if (p instanceof FinError) return Stream.fail(p);
        if (s === undefined) return Stream.fail(unavailable());
        const conn = connOf(options);
        const clientId = (options as Options).client?.id;
        if (conn === undefined || clientId === undefined) return Stream.die(new Error("plugin.ui.subscribe has no connection"));
        return Stream.unwrap(
          Effect.map(s.resolveBranch(payload.projectId, payload.branch), (branch) =>
            Stream.callback<PluginUiStreamItem, FinError>(
              (queue) =>
                Effect.gen(function* () {
                  const off = s.hub.add({ conn, projectId: payload.projectId, branch, who: { kind: p.kind, id: p.id }, principal: () => d.connections.get(clientId)?.principal, push: (i) => void Queue.offerUnsafe(queue, i) });
                  if (off === undefined) return yield* Effect.fail(finError("INVALID_REQUEST", `a connection watches at most ${UI_STREAMS_PER_CONNECTION} plugin UI streams`, { reason: "tooManyStreams", limit: UI_STREAMS_PER_CONNECTION }, "Close a stream this connection no longer reads, or move one with plugin.ui.subscribe.update."));
                  yield* Effect.addFinalizer(() => Effect.sync(off));
                }),
              { bufferSize: UI_STREAM_BUFFER, strategy: "sliding" },
            ),
          ),
        );
      }),
    "plugin.ui.subscribe.update": (payload: PluginUiSubscribeRequest, options: object): Effect.Effect<Record<string, never>, FinError> =>
      d.guard(
        "plugin.ui.subscribe.update",
        Effect.gen(function* () {
          const p = person("plugin.ui.subscribe.update", options);
          if (p instanceof FinError) return yield* Effect.fail(p);
          if (s === undefined) return yield* Effect.fail(unavailable());
          const conn = connOf(options);
          const branch = yield* s.resolveBranch(payload.projectId, payload.branch);
          if (conn === undefined || !s.hub.move(conn, payload.projectId, branch)) {
            return yield* Effect.fail(finError("INVALID_REQUEST", "this connection does not watch that project", { projectId: payload.projectId, reason: "notSubscribed" }));
          }
          return {};
        }),
      ),
    /** `plugin.ui.render` of a reveal (`rpc.ts`): the open checked again, then the render with its ids. */
    openReveal: (p: Principal, req: PluginUiRenderRequest & { readonly reveal: string }, options: object): Effect.Effect<PluginUiRenderResult, FinError> => {
      if (s === undefined) return Effect.fail(unavailable());
      const conn = connOf(options);
      if (conn === undefined) return Effect.fail(finError("NOT_FOUND", "there is no such reveal to open", { kind: "reveal", id: req.reveal }));
      return Effect.flatMap(s.notices.open(conn, p, req.reveal, { projectId: req.projectId, branch: req.branch ?? "main", plugin: req.plugin, surface: req.surface }), ({ args, checked }) =>
        s.render.render(p, req, Object.keys(args).length === 0 ? { checked } : { args, checked }),
      );
    },
  };
}
