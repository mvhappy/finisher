// An advisory plugin handler whose plugin a registry revokes while its job waits (7F plan Task 14,
// #980 review): the real lifecycle over a real registry (`plugins-fixture.ts`), the plugin layer
// (`plugins/host/hooks.ts`) over the real plugin tables, and a fake job engine whose queued job
// fails with what the lifecycle's process stop fails it with.
//
// - A refresh that applies a signed `disable` advisory sets the row `revoked` and `enabled: false`
//   and fails the plugin's queued jobs `PLUGIN_REVOKED`: an advisory handler (`onTimeout: allow`)
//   lapses (`advisory`), a guard keeps failing closed `revoked`.
// - A person's plain disable is not a revocation: the queued job fails `PLUGIN_DISABLED`, a single
//   failure with no `closed` state, which the handler's `onTimeout` decides (`hooks/engine.ts`).
import type { FinError, HookEvent } from "@finisher/contracts";
import type { PluginHookRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import type { HookAt } from "../src/hooks/engine.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { systemInvoker } from "../src/plugins/host/rights.ts";
import { advisory, as, CONSOLE, code, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const GATE = "@acme/gate";

/** A code plugin with an advisory `PreCommand` handler (`advice`) and a guard (`guard`). */
const gated = (version: string) => ({
  ...code(GATE, version, [{ perm: "hooks:observe", hooks: ["PreCommand"] }]),
  manifest: { hostApi: "^1.2", contributes: { hooks: [{ event: "PreCommand", handler: "advice", onTimeout: "allow" }, { event: "PreCommand", handler: "guard" }] } },
});
const hookRow = (handler: string): ConfiguredHook => ({ layer: "plugin", source: GATE, id: handler, event: "PreCommand" as HookEvent, plugin: GATE, ...(handler === "advice" ? { onTimeout: "allow" as const } : {}) });
const REQ: PluginHookRequest = { event: "PreCommand", v: 1, payload: {} };
const SYSTEM: HookAt = { principal: systemInvoker("library") };

/**
 * The plugin installed and enabled, its hooks over the real tables; a submitted job waits until
 * `during` (a lifecycle change) has run, then fails with what the lifecycle stopped it with.
 */
async function rig(during: (s: Setup) => Promise<unknown>) {
  let failed: FinError | undefined;
  const s = await f.setup({ packages: [gated("1.0.0")] }, { host: { stop: (_id, o) => Effect.sync(() => void (failed = o?.fail ?? failed)), enabled: () => undefined, confined: () => false } });
  const { plan } = await run(s.life.plan({ id: GATE }, CONSOLE));
  await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
  s.tables.setState(GATE, true, "active", f.now);
  const hooks = makePluginHooks({ serverData: f.serverData, tables: s.tables, rightsOf: () => ({ projects: "all" }) as never });
  hooks.bind({
    submit: () => Effect.succeed({ id: "j1" } as never),
    wait: (ids: readonly string[]) =>
      Effect.promise(async () => {
        await during(s);
        return [{ id: ids[0], state: "failed", error: failed }] as never;
      }),
    cancel: () => Effect.void,
  } as never);
  return { s, hooks };
}

const revoke = async (s: Setup) => {
  f.publish(s.reg, { advisories: [advisory(GATE, "<1.1.0")] });
  await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
};

describe("a revocation while the hook job waits", () => {
  test("queued_registry_revocation_advisory_lapses: the row ends revoked and disabled; the advisory handler lapses", async () => {
    const { s, hooks } = await rig(revoke);
    expect(await hooks.run(hookRow("advice"), REQ, SYSTEM)).toMatchObject({ kind: "unavailable", closed: "revoked", advisory: true });
    expect(s.tables.installedOne(GATE)).toMatchObject({ enabled: false, state: "revoked" });
  });

  test("queued_registry_revocation_guard_blocks: the guard's job refused PLUGIN_REVOKED fails closed revoked", async () => {
    const { hooks } = await rig(revoke);
    const r = await hooks.run(hookRow("guard"), REQ, SYSTEM);
    expect(r).toMatchObject({ kind: "unavailable", closed: "revoked" });
    expect(r).not.toHaveProperty("advisory");
  });

  test("queued_person_disable_is_not_a_revocation: PLUGIN_DISABLED is a single failure, no closed state, no lapse", async () => {
    const { s, hooks } = await rig((t) => run(t.life.disable(GATE)));
    const r = await hooks.run(hookRow("advice"), REQ, SYSTEM);
    expect(r).toMatchObject({ kind: "unavailable", detail: "PLUGIN_DISABLED" });
    expect(r).not.toHaveProperty("closed");
    expect(r).not.toHaveProperty("advisory");
    expect(s.tables.installedOne(GATE)).toMatchObject({ enabled: false, state: "disabled" });
  });
});
