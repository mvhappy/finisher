// The server's file commands before their engine is bound (#942 review round 3): the engine's
// start recovers a job stopped in its `onSucceeded` hook while the engine layer is still being
// built, and `plugins.bind(engine)` comes after (`main.ts`). A recovered export's handler waits for
// the bind (bounded) instead of failing the job `PLUGIN_RUNTIME_UNAVAILABLE {reason:
// engineNotBound}` with its files already placed.
import type { FinError } from "@finisher/contracts";
import { Effect, Exit, Fiber } from "effect";
import { describe, expect, test } from "vitest";
import type { JobEngine } from "../src/jobs/api.ts";
import type { FileOutputCtx } from "../src/jobs/kinds/plugin.file.ts";
import { serverPluginFiles } from "../src/plugins/files/service.ts";

const deps = (bindWaitMs?: number) =>
  ({
    serverData: "/nonexistent-server-data",
    tables: { grants: () => [] },
    commands: { rows: () => [], fileCommandsOf: () => [] },
    host: {},
    projects: {},
    ...(bindWaitMs === undefined ? {} : { bindWaitMs }),
  }) as unknown as Parameters<typeof serverPluginFiles>[0];

/** An export's answer with no destination the host resolved: the handler, once reached, refuses it `JOB_PARAMS_INVALID {field: out}`. */
const ctx = { job: { id: "01jobbind000000000000000000", params: { direction: "export" } }, result: { direction: "export", files: [] }, sent: {}, outDir: "/nonexistent/out", command: { name: "x", direction: "export" }, rerun: true } as unknown as FileOutputCtx;

const errorOf = (e: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isFailure(e) ? Exit.findErrorOption(e).pipe((o) => (o._tag === "Some" ? o.value : undefined)) : undefined);

describe("plugin.file directions before the engine is bound", () => {
  test("a recovered export waits for the bind and reaches its handler", async () => {
    const files = serverPluginFiles(deps());
    const pending = Effect.runPromiseExit(files.directions.export(ctx));
    // Bound only after the handler was called, as a recovered hook runs before `plugins.bind`.
    await new Promise((r) => setTimeout(r, 20));
    files.bind({} as JobEngine);
    const e = errorOf(await pending);
    expect([e?.code, e?.details]).toEqual(["JOB_PARAMS_INVALID", { field: "out" }]);
  });

  test("a wait that ends, by its deadline or an interrupt, leaves nothing waiting (#942 review round 4)", async () => {
    const files = serverPluginFiles(deps(30));
    await Promise.all([1, 2, 3].map(() => Effect.runPromiseExit(files.directions.export(ctx))));
    expect(files.waiting()).toBe(0);
    const long = serverPluginFiles(deps(60_000));
    const fiber = Effect.runFork(long.directions.export(ctx));
    await new Promise((r) => setTimeout(r, 20));
    expect(long.waiting()).toBe(1);
    await Effect.runPromise(Fiber.interrupt(fiber));
    expect(long.waiting()).toBe(0);
  });

  test("an engine never bound is refused after the wait", async () => {
    const files = serverPluginFiles(deps(30));
    const e = errorOf(await Effect.runPromiseExit(files.directions.export(ctx)));
    expect([e?.code, e?.details]).toEqual(["PLUGIN_RUNTIME_UNAVAILABLE", { kind: "plugin.file", reason: "engineNotBound" }]);
  });
});
