// A plugin that declares `models` enables when the model licence gate passes (8C Decision 9,
// Task 15a); 8B Decision 18's blanket refusal is gone. The gate itself is `fin-plugin-api`'s
// (pl §18.2's list); here it is checked through the host's enable path and the plan.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { Audit } from "../src/control/audit.ts";
import { makePluginHost, PLUGIN_HOST_API } from "../src/plugins/host/processes.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { as, CONSOLE, code, codeOf, failure, hooks, plugins, run } from "./support/plugins-fixture.ts";

const f = plugins();
const ID = "@acme/lens";

const model = (license: string, id = "m1") => ({ id, url: `https://models.example.org/${id}.onnx`, sha256: "a".repeat(64), bytes: 10, license, purpose: "plugin.model.purpose" });
/** A registry package whose manifest declares `models` (and the message its purpose names). */
const withModels = (models: object[], id = ID) => ({
  ...code(id, "1.0.0"),
  files: { "dist/plugin.mjs": "export {};\n", "messages/en.json": JSON.stringify({ "plugin.model.purpose": "A test model" }) },
  manifest: { messages: "messages", locales: ["en"], models },
});

async function rig(packages: object[]) {
  const host = makePluginHost({ serverData: f.serverData, control: f.control, tables: new PluginTables(f.control), audit: new Audit(f.control, () => f.now), clock: () => f.now });
  const s = await f.setup({ packages }, { host: host.hooks });
  return { host, s };
}

describe("models and the licence gate", () => {
  test("models_enable_when_gate_passes", async () => {
    const { s } = await rig([withModels([model("MIT"), model("CC-BY-4.0", "m2")])]);
    const plan = (await run(s.life.plan({ id: ID }, CONSOLE))).plan;
    expect(plan.warnings?.map((w: { code: string }) => w.code) ?? []).not.toContain("modelLicence");
    await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    const e = await failure(s.h["plugin.enable"]({ id: ID }, as(CONSOLE)));
    expect(e, JSON.stringify(e)).toBeUndefined();
    expect(s.tables.installedOne(ID)).toMatchObject({ enabled: true, state: "active" });
  });

  test("models_off_list_warns_for_registry", async () => {
    const { s } = await rig([withModels([model("MIT"), model("OpenRAIL-M", "m2")])]);
    const plan = (await run(s.life.plan({ id: ID }, CONSOLE))).plan;
    expect(plan.warnings).toContainEqual({ code: "modelLicence", details: { model: "m2", license: "OpenRAIL-M" } });
    await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(await codeOf(s.h["plugin.enable"]({ id: ID }, as(CONSOLE)))).toBeUndefined();
    expect(s.tables.installedOne(ID)).toMatchObject({ enabled: true, state: "active" });
  });

  test("a non-commercial model is refused from the registry too", async () => {
    // Publishing refuses it before any plan exists (`licenceNonCommercial`, never only a warning).
    await expect(rig([withModels([model("CC-BY-NC-4.0")])])).rejects.toThrow(/non-commercial licence/);
  });

  test("models_refused_off_list_for_bundled", async () => {
    const root = join(f.tmp, "bundled");
    const dir = join(root, "lens");
    mkdirSync(join(dir, "dist"), { recursive: true });
    mkdirSync(join(dir, "messages"));
    writeFileSync(join(dir, "dist", "plugin.mjs"), "export {};\n");
    writeFileSync(join(dir, "messages", "en.json"), JSON.stringify({ "plugin.model.purpose": "A test model" }));
    const manifest = (license: string) =>
      JSON.stringify({
        manifestVersion: 1, id: "@finisher/lens", version: "1.0.0", kind: "code", hostApi: "^1.0", license: "MIT", publisher: { name: "Finisher" },
        platforms: ["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "win32-x64", "win32-arm64"],
        runtime: { type: "node", main: "dist/plugin.mjs", node: ">=24.0" }, permissions: [{ perm: "project:read" }],
        messages: "messages", locales: ["en"], models: [model(license)],
      });
    const sync = async (license: string) => {
      writeFileSync(join(dir, "finisher-plugin.json"), manifest(license));
      const host = makePluginHost({ serverData: f.serverData, control: f.control, tables: new PluginTables(f.control), audit: new Audit(f.control, () => f.now), clock: () => f.now });
      const s = f.service({ bundledRoot: root, host: host.hooks });
      s.native.setBundledForTest(JSON.stringify([{ id: "@finisher/lens", version: "1.0.0", treeHash: hooks.treeHash(dir) }]));
      return { s, status: await run(s.plugins.syncBundled()) };
    };
    const bad = await sync("OpenRAIL-M");
    expect(bad.status.plugins).toEqual([expect.objectContaining({ id: "@finisher/lens", ok: false, code: "MODEL_LICENCE_REFUSED" })]);
    expect(bad.s.tables.installedOne("@finisher/lens")).toBeUndefined();
    // On the list it installs and enables (the enable half fails without Task 15a's change).
    const good = await sync("MIT");
    expect(good.status.plugins).toEqual([expect.objectContaining({ id: "@finisher/lens", ok: true })]);
    expect(good.s.tables.installedOne("@finisher/lens")).toMatchObject({ source: "bundled", kind: "code" });
    expect(await codeOf(good.s.h["plugin.enable"]({ id: "@finisher/lens" }, as(CONSOLE)))).toBeUndefined();
    expect(good.s.tables.installedOne("@finisher/lens")).toMatchObject({ enabled: true, state: "active" });
  });

  test("host_api_serves_analyzers", () => {
    // 1.4 added analyzers; 1.5 (model schema 8) still consumes them.
    expect(PLUGIN_HOST_API).toBe("1.6.0");
  });
});
