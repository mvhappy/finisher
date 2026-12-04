// The SDK's surface entry (plan 8K Task 8, first-class spec §5.4) against a fake host over real
// stdio: a plugin with `surfaces` announces `plugin.ui` v1, a `ui.render {surface, context}` job
// reaches the handler named by the surface's id, its value is the job's `{state}`, an unknown
// surface is `PLUGIN_PROTOCOL {reason: unknownSurface, surface}`, and a plugin without surfaces
// refuses the kind. The contract is `crates/fin-plugin-sdk/tests/fixtures/surface-contract.json`,
// which the Rust SDK's `tests/surface.rs` answers too.
import { mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { StartJob } from "@finisher/core-types";
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { UI_KIND, UI_KIND_VERSION } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
import { context, FakeHost } from "./fake-host.ts";

const CONTRACT = JSON.parse(readFileSync(join(import.meta.dirname, "../../../crates/fin-plugin-sdk/tests/fixtures/surface-contract.json"), "utf8")) as {
  readonly render: { readonly surface: string; readonly context: Record<string, unknown>; readonly state: unknown };
  readonly unknown: { readonly code: string; readonly reason: string };
};

let tmp: string;
let surfaces: string;
let hooks: string;
const hosts: FakeHost[] = [];

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sdk-surface-")));
  surfaces = join(tmp, "surfaces.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "surface-plugin.ts"), outfile: surfaces });
  hooks = join(tmp, "hooks.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "hook-plugin.ts"), outfile: hooks });
});

afterEach(() => {
  for (const h of hosts.splice(0)) h.kill();
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

let jobs = 0;
const render = (surface: string, ctx: Record<string, unknown> = {}): StartJob =>
  ({ id: `u${++jobs}`, kind: "plugin.ui", kindVersion: 1, attempt: 1, params: { surface, context: ctx, project: "p1", branch: "main" }, extra: context() }) as StartJob;

function start(main: string, warm = true): FakeHost {
  const h = new FakeHost(warm ? [main, "--warm"] : [main]);
  hosts.push(h);
  return h;
}

test("sdk_dispatches_surface_handler", async () => {
  expect([UI_KIND, UI_KIND_VERSION]).toEqual(["plugin.ui", 1]);
  const h = start(surfaces);
  const hello = await h.next((m) => m.t === "hello");
  expect((hello as { kinds?: unknown }).kinds).toEqual([
    { kind: "plugin.command", version: 1 },
    { kind: "plugin.ui", version: 1 },
  ]);
  // The handler named by the surface's id; its value is the job's `{state}`.
  expect(await h.run(render(CONTRACT.render.surface, CONTRACT.render.context))).toMatchObject({ t: "result", value: { state: CONTRACT.render.state } });
  expect(await h.run(render("takes"))).toMatchObject({ t: "result", value: { state: { rows: [{ title: "0 selected" }], renders: 2 } } });
  // An unknown surface, and the handler's own error, are the job's error.
  expect(await h.run(render("nope"))).toMatchObject({ t: "error", error: { code: CONTRACT.unknown.code, details: { reason: CONTRACT.unknown.reason, surface: "nope" } } });
  expect(await h.run(render("fails"))).toMatchObject({ t: "error", error: { code: "MY_CODE" } });
  expect(h.problems).toEqual([]);

  // A plugin without surfaces neither announces the kind nor serves it.
  const plain = start(hooks, false);
  const hello2 = await plain.next((m) => m.t === "hello");
  expect(((hello2 as { kinds?: Array<{ kind: string }> }).kinds ?? []).map((k) => k.kind)).not.toContain("plugin.ui");
  expect(await plain.run(render("takes"))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "kind", kind: "plugin.ui" } } });
});
