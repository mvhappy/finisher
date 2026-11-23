// The `plugin.hook` kind refuses, before its process is reached, a request that names the
// project's folder (#439): a job queued by a host built before #439 (its row persisted, the
// server restarted) would otherwise carry `project.dir` to the plugin's stdin unchanged.
import type { JobView } from "@finisher/contracts";
import type { PluginContext } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
import { HOOK_KIND, pluginHookKind } from "../src/jobs/kinds/plugin.hook.ts";
import type { PluginHookSource } from "../src/hooks/wiring.ts";

const source = { timeoutOf: () => 5 } as unknown as PluginHookSource;
const kind = pluginHookKind({ contextOf: () => ({}) as PluginContext, source });
const job = (project: Record<string, unknown>): JobView =>
  ({ id: "j1", kind: HOOK_KIND, via: { plugin: "@test/probe@1.0.0" }, params: { handler: "guard", request: { event: "PreCommand", v: 1, project, payload: {} } } }) as unknown as JobView;
const prepare = (j: JobView) => Effect.runPromiseExit(kind.prepare!({ job: j } as never) as Effect.Effect<unknown, unknown>);

describe("plugin.hook kind (#439)", () => {
  test("a legacy request naming the project's folder is refused at every attempt, before the plugin", async () => {
    expect(kind.prepareEachAttempt).toBe(true);
    const legacy = await prepare(job({ id: "p1", dir: "/synthetic/project" }));
    expect(Exit.isFailure(legacy)).toBe(true);
    const e = Exit.isFailure(legacy) ? (Exit.findErrorOption(legacy) as { value?: { code?: string; details?: Record<string, unknown> } }).value : undefined;
    expect(e).toMatchObject({ code: "PLUGIN_PROTOCOL", details: { reason: "hookRequestDir" } });
    expect(JSON.stringify(e)).not.toContain("/synthetic/project");
    expect(Exit.isSuccess(await prepare(job({ id: "p1" })))).toBe(true);
  });
});
