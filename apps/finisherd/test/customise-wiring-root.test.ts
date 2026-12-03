// Customisation reads one server data folder (`customise/wiring.ts`): the canonical one the
// installed store is read from too, resolved once at startup. A person's packs, their staging
// folder and the layer files are not reached through a link afresh at each read, so retargeting
// a linked server data folder later changes nothing customisation reads. An installed pack's
// facts are read from a store folder that is no link, by a validator that reads no link below it.
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ValidationReport } from "@finisher/core-types";
import { validateManifest } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { loadRoles } from "../src/agent/roles.ts";
import { NO_PACK_CONTENT } from "../src/agent/definitions/pack-content.ts";
import { serverPackDir } from "../src/customise/paths.ts";
import { customiseWiring, installedFacts } from "../src/customise/wiring.ts";
import { PluginTables } from "../src/plugins/tables.ts";

/** The bundled agents pack's roles, which the saved prompt names. */
const ROLES = loadRoles(new URL("../../../resources/plugins/bundled/agents/roles/", import.meta.url), "@finisher/agents");

let tmp: string;
let control: ControlStore;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-customise-root-"));
});
afterEach(async () => {
  await control?.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** A folder link (a junction on Windows, which needs no privilege). */
const linkDir = (target: string, path: string) => symlinkSync(target, path, process.platform === "win32" ? "junction" : "dir");

/** `settings.json` in `serverData` with one saved prompt named `name`. */
function savedPrompt(serverData: string, name: string) {
  const prompt = { name, title: `Prompt ${name}`, role: "editor", mode: "draft", template: "Tighten the {{scope}} pass", params: [{ name: "scope", type: "enum", values: ["intro", "outro"], default: "intro" }] };
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { savedPrompts: [prompt] } }));
}

/** `@local/server` in `serverData`: a content pack with the bundled `bold` caption style. */
function serverPack(serverData: string): string {
  const dir = serverPackDir(serverData);
  mkdirSync(join(dir, "messages"), { recursive: true });
  mkdirSync(join(dir, "styles"));
  const contributes = { captionStyles: [{ name: "bold", file: "styles/bold.json" }] };
  writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ manifestVersion: 1, id: "@local/server", version: "0.1.0", kind: "content", hostApi: "^1.6", requires: ["kind:captionStyles"], license: "MIT", publisher: { name: "Me" }, messages: "messages", locales: ["en"], contributes }));
  writeFileSync(join(dir, "messages", "en.json"), "{}");
  writeFileSync(join(dir, "styles", "bold.json"), readFileSync(new URL("../../../resources/plugins/bundled/captions-basic/styles/bold.json", import.meta.url)));
  return dir;
}

test("a linked server data folder is resolved once: retargeting it later reads nothing new", async () => {
  const real = join(tmp, "real");
  const other = join(tmp, "other");
  const link = join(tmp, "link");
  mkdirSync(real);
  mkdirSync(other);
  serverPack(real);
  savedPrompt(real, "mine");
  savedPrompt(other, "theirs");
  linkDir(real, link);
  control = openControlStore(real, { serverId: "sid", checkpoint: false });
  const c = customiseWiring({
    serverData: link,
    control,
    plugins: { tables: new PluginTables(control), content: { useLocal: () => {}, useOffer: () => {} } as never },
    // `rules.serverData` is the link: customisation reads the resolved folder whatever it says.
    agent: { rules: { serverData: link }, roleCatalogue: { promptRoleOf: (_pack, name) => ROLES.get(name) }, packContent: NO_PACK_CONTENT, ruleStore: { trustOf: () => undefined, moveCustomiseTrust: () => false } },
    projects: { dirOf: () => undefined, indexedDirOf: () => undefined },
    log: () => {},
  });
  // The link now leads to a folder with no pack and another prompt: what customisation reads
  // (the packs, the layer files, the saved prompts) does not follow it.
  unlinkSync(link);
  linkDir(other, link);
  const built = await c.sources.build();
  expect(built.problems).toEqual([]);
  expect(built.snapshot.savedPrompts).toEqual(["mine"]);
  const ids = (await c.packs()).map((p) => p.id);
  expect(ids).toContain("@local/server");
});

describe("an installed pack's facts", () => {
  const validated = () => {
    const calls: string[] = [];
    return { calls, validate: async (dir: string) => (calls.push(dir), { ok: true, manifest: { contributes: { formatTemplates: ["templates/reel.json"] } } }) as unknown as ValidationReport };
  };

  test("a linked templates folder: the template names are not read through it", async () => {
    const dir = join(tmp, "store");
    const outside = join(tmp, "outside");
    mkdirSync(dir);
    mkdirSync(outside);
    writeFileSync(join(outside, "reel.json"), JSON.stringify({ name: "planted" }));
    writeFileSync(join(dir, "finisher-plugin.json"), "{}");
    linkDir(outside, join(dir, "templates"));
    const v = validated();
    await expect(installedFacts(dir, v.validate, "@acme/pack")).rejects.toThrow(/templates is a link/);
  });

  test("the validator reads no link below the pack: a linked styles folder is refused, a node_modules link is not", async () => {
    const dir = serverPack(tmp);
    const check = async () => JSON.parse(await validateManifest(dir, "local")) as ValidationReport;
    mkdirSync(join(tmp, "elsewhere"));
    linkDir(join(tmp, "elsewhere"), join(dir, "node_modules"));
    expect((await check()).errors ?? []).toEqual([]);
    renameSync(join(dir, "styles"), join(tmp, "styles-outside"));
    linkDir(join(tmp, "styles-outside"), join(dir, "styles"));
    const report = await check();
    expect(report.ok).toBe(false);
    expect(JSON.stringify(report.errors)).toContain("styles/bold.json");
  });

  test("a linked store folder is refused before the validator reads it", async () => {
    const real = join(tmp, "real-store");
    mkdirSync(join(real, "templates"), { recursive: true });
    writeFileSync(join(real, "templates", "reel.json"), JSON.stringify({ name: "reel" }));
    writeFileSync(join(real, "finisher-plugin.json"), JSON.stringify({ contributes: { formatTemplates: ["templates/reel.json"] } }));
    const dir = join(tmp, "store");
    linkDir(real, dir);
    const v = validated();
    await expect(installedFacts(dir, v.validate, "@acme/pack")).rejects.toThrow(/pack folder is a link/);
    expect(v.calls).toEqual([]);
    // The same folder reached without a link: read, the template named.
    await expect(installedFacts(real, v.validate, "@acme/pack")).resolves.toBeDefined();
    expect(v.calls).toEqual([real]);
  });

  test("a link the validator never reads (a developer's node_modules) is left alone", async () => {
    const dir = join(tmp, "dev");
    mkdirSync(join(dir, "templates"), { recursive: true });
    mkdirSync(join(tmp, "elsewhere"));
    writeFileSync(join(dir, "templates", "reel.json"), JSON.stringify({ name: "reel" }));
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ contributes: { formatTemplates: ["templates/reel.json"] } }));
    linkDir(join(tmp, "elsewhere"), join(dir, "node_modules"));
    const v = validated();
    const facts = await installedFacts(dir, v.validate, "@acme/dev");
    expect(v.calls).toEqual([dir]);
    expect(JSON.stringify(facts)).toContain("reel");
  });

  test("a store folder that is not there is the pack's problem, PLUGIN_MANIFEST_INVALID", async () => {
    const v = validated();
    await expect(installedFacts(join(tmp, "gone"), v.validate, "@acme/pack")).rejects.toMatchObject({ code: "PLUGIN_MANIFEST_INVALID", message: expect.stringMatching(/pack folder is not there/) });
    expect(v.calls).toEqual([]);
  });
});
