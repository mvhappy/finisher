// The surface writes' RPCs (plan 8K Task 10; first-class spec §5.4, §5.15): `plugin.ui.act`
// (every surface write: an action reference and the gesture inputs it declares) and the shell's
// `plugin.ui.confirm` (a challenged write's token, on the connection that was asked; never a
// panel bridge method), both through the one gate (`confirm.ts`); `plugin.ui.actions` and
// `plugin.ui.card`, which mint references (`actions.ts`); and a person's surfaces-edit choice,
// `plugin.ui.edit.set` (audited as `plugin.uiEdit`) and `plugin.ui.edit.list` (`edit-record.ts`).
// People only, as each rule says (`only: "people"`), checked again here with the chain's answer.
// A write runs as `plugin.command.run` does (`command-rpc.ts`' runner of the call's connection):
// the commit is the person's own `tx.commit` through the chain. The request schemas refuse
// anything but what they name (`contracts/strict.ts`): no `via`, arguments, project, branch,
// instance or card beside an action reference.
import { type FinError, type Principal, RULE_WHO } from "@finisher/contracts";
import type { PluginCommandRunResult, PluginUiActions, PluginUiActionsRequest, PluginUiActRequest, PluginUiCard, PluginUiCardRequest, PluginUiConfirmRequest, PluginUiEditList, PluginUiEditListRequest, PluginUiEditSetRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { chainOf } from "../../chain/chain.ts";
import { wrongKind } from "../../chain/fixes.ts";
import type { Connections } from "../../connections.ts";
import type { AuditInput } from "../../control/audit.ts";
import { finError } from "../../errors.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import { ANONYMOUS } from "../../principal.ts";
import { callerOf } from "../host/command-data.ts";
import type { CommandRunner } from "../host/command-run.ts";
import { commandRunnerOf } from "../host/command-rpc.ts";
import type { Caller } from "./confirm.ts";
import { uiServiceOf } from "./rpc.ts";
import type { UiService } from "./service.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface ActHandlerDeps {
  readonly guard: Guard;
  readonly principalOf: (options: object) => Principal | undefined;
  /** `undefined`: this server runs no plugins (`PLUGIN_RUNTIME_UNAVAILABLE`). */
  readonly service: UiService | undefined;
  readonly connections: Pick<Connections, "transport">;
  /** The command run of a call's connection (`command-rpc.ts`). */
  readonly runner: (options: object) => CommandRunner | undefined;
  readonly audit: { append(input: AuditInput): void };
  readonly clock?: () => number;
}

const unavailable = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugins", {});

export function actHandlers(d: ActHandlerDeps) {
  const clock = d.clock ?? Date.now;
  /** The call's person, connection and service, or why not. */
  const asPerson = <A>(tag: string, options: object, use: (p: Principal, conn: string, s: UiService) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> =>
    d.guard(
      tag,
      Effect.suspend(() => {
        const p = d.principalOf(options);
        if (p === undefined || !RULE_WHO.people.test(p)) return Effect.fail(wrongKind(tag, p ?? ANONYMOUS, "people"));
        const id = (options as { readonly client?: { readonly id: number } }).client?.id;
        if (d.service === undefined || id === undefined) return Effect.fail(unavailable());
        return use(p, `${d.connections.transport}:${id}`, d.service);
      }),
    );
  /** The write's caller: the run commits as `p` on this call's connection. */
  const callerFor = (p: Principal, conn: string, options: object): Caller | undefined => {
    const r = d.runner(options);
    return r === undefined ? undefined : { conn, principal: p, run: (req, pinned) => r.run(p, req, callerOf(options), { pinned }) };
  };
  const write = (tag: string, options: object, go: (s: NonNullable<UiService["gate"]>, c: Caller) => Effect.Effect<PluginCommandRunResult, FinError>) =>
    asPerson(tag, options, (p, conn, s) => {
      const c = callerFor(p, conn, options);
      return s.gate === undefined || c === undefined ? Effect.fail(unavailable()) : go(s.gate, c);
    });

  return {
    "plugin.ui.act": (payload: PluginUiActRequest, options: object): Effect.Effect<PluginCommandRunResult, FinError> =>
      write("plugin.ui.act", options, (gate, c) => gate.act(c, payload.actionRef, payload.inputs ?? {})),
    "plugin.ui.confirm": (payload: PluginUiConfirmRequest, options: object): Effect.Effect<PluginCommandRunResult, FinError> =>
      write("plugin.ui.confirm", options, (gate, c) => gate.confirm(c, payload)),
    "plugin.ui.actions": (payload: PluginUiActionsRequest, options: object): Effect.Effect<PluginUiActions, FinError> =>
      asPerson("plugin.ui.actions", options, (p, conn, s) => s.mint.menus({ conn, principal: p }, payload)),
    "plugin.ui.card": (payload: PluginUiCardRequest, options: object): Effect.Effect<PluginUiCard, FinError> =>
      asPerson("plugin.ui.card", options, (p, conn, s) => s.mint.card({ conn, principal: p }, payload)),
    "plugin.ui.edit.set": (payload: PluginUiEditSetRequest, options: object): Effect.Effect<PluginUiEditList, FinError> =>
      asPerson("plugin.ui.edit.set", options, (p, _conn, s) =>
        Effect.suspend(() => {
          const edits = s.edits;
          if (edits === undefined) return Effect.fail(unavailable());
          // An installed plugin's only (enabled or not): an uninstall clears them.
          if (s.installed(payload.plugin) === undefined) return Effect.fail(finError("PLUGIN_NOT_FOUND", `${payload.plugin} is not installed`, { plugin: payload.plugin }));
          if (edits.set(payload.plugin, payload.projectId, payload.allow, `${p.kind}:${p.id}`, clock())) {
            d.audit.append({ kind: "plugin.uiEdit", principal: { kind: p.kind, id: p.id }, outcome: "ok", details: { rpc: "plugin.ui.edit.set", pluginId: payload.plugin, projectId: payload.projectId, allow: payload.allow } });
          }
          return Effect.succeed({ records: edits.list(payload.projectId) });
        }),
      ),
    "plugin.ui.edit.list": (payload: PluginUiEditListRequest, options: object): Effect.Effect<PluginUiEditList, FinError> =>
      asPerson("plugin.ui.edit.list", options, (_p, _conn, s) => (s.edits === undefined ? Effect.fail(unavailable()) : Effect.succeed({ records: s.edits.list(payload.projectId) }))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const h = actHandlers({
    guard: ctx.guard,
    principalOf: (options) => chainOf(options)?.principal,
    service: uiServiceOf(ctx),
    connections: ctx.connections,
    runner: commandRunnerOf(ctx),
    audit: ctx.audit,
  });
  return {
    "plugin.ui.act": (payload: unknown, options: object) => h["plugin.ui.act"](payload as PluginUiActRequest, options),
    "plugin.ui.confirm": (payload: unknown, options: object) => h["plugin.ui.confirm"](payload as PluginUiConfirmRequest, options),
    "plugin.ui.actions": (payload: unknown, options: object) => h["plugin.ui.actions"](payload as PluginUiActionsRequest, options),
    "plugin.ui.card": (payload: unknown, options: object) => h["plugin.ui.card"](payload as PluginUiCardRequest, options),
    "plugin.ui.edit.set": (payload: unknown, options: object) => h["plugin.ui.edit.set"](payload as PluginUiEditSetRequest, options),
    "plugin.ui.edit.list": (payload: unknown, options: object) => h["plugin.ui.edit.list"](payload as PluginUiEditListRequest, options),
  };
};
