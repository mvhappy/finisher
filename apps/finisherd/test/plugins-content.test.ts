// Content consumers (8A plan Task 12a): the enabled content packs' font catalogs join the
// server's catalog (and leave it with the pack), and `plugin.content.get` serves a pack's
// caption styles and (6E Task 2b, host API 1.3) its format templates. Over fin-node's `Registry`
// and `FontManager` and the real `resources/plugins/bundled`; fonts come from a loopback server.
import { chmodSync, cpSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError, PluginContentStyle, PluginContentTemplate } from "@finisher/contracts";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { catalogJson, FontServer, sha256 } from "../../../packages/fin-node/test/fontserver.ts";
import { type FontsShape, makeFonts } from "../src/fonts.ts";
import type { FontSink } from "../src/plugins/content.ts";
import { rpcHandlers as mediaHandlers } from "../src/media/rpc.ts";
import { managedForbids } from "../src/customise/enablement.ts";
import type { ManagedDoc } from "../src/customise/types.ts";
import { advisory, AGENT, as, CONSOLE, code, codeOf, failure, hooks, plugins, run, type Setup } from "./support/plugins-fixture.ts";

const f = plugins();
const REAL = fileURLToPath(new URL("../../../resources/plugins/bundled", import.meta.url));
/** A style file of the bundled pack: the built-in preset of that name without its `id` (`fin-node`'s `bundled.rs` pins it). */
const presetFile = (name: string) => JSON.parse(readFileSync(join(REAL, "captions-basic", "styles", `${name}.json`), "utf8")) as Record<string, unknown>;

let scope: Scope.Closeable;
let fonts: FontsShape;
let server: FontServer;

beforeEach(async () => {
  process.env.FIN_FONTS_TEST_BACKOFF_MS = "0";
  process.env.FIN_FONTS_TEST_NO_PROXY = "1";
  server = await FontServer.start();
  scope = Effect.runSync(Scope.make());
  fonts = await Effect.runPromise(Scope.provide(scope)(makeFonts(f.serverData, { settingsPollMs: 60_000 })));
});

afterEach(async () => {
  await Effect.runPromise(Scope.close(scope, Exit.void));
  await server.close();
  delete process.env.FIN_FONTS_TEST_BACKOFF_MS;
  delete process.env.FIN_FONTS_TEST_NO_PROXY;
});

/** The font manager as the plugins service takes it. */
const sink = (): FontSink => (packs) => fonts.setExtraCatalogs(packs);
const options = () => ({ fonts: sink() });

/** A font catalog file of one entry `id` for the `sans` test font, served by the loopback server. */
const catalogOf = (id: string, seed = "sans") => {
  const bytes = hooks.testFont(seed === "sans" ? "sans" : `big:4096:${seed}`);
  return { bytes, text: catalogJson([{ id, bytes, url: server.serve(`${id}.ttf`, bytes) }]) };
};
const fontPack = (id: string, version: string, ...catalogs: string[]) => ({
  id,
  version,
  files: Object.fromEntries(catalogs.map((c, i) => [`fonts/catalog${i}.json`, c])),
  contributes: { fontCatalogs: catalogs.map((_, i) => ({ file: `fonts/catalog${i}.json` })) },
});

const catalogIds = async () => (await run(fonts.catalog())).entries.map((e) => e.id);
const BUILTIN = async () => (await catalogIds()).filter((id) => !id.startsWith("acme") && !id.startsWith("other"));

async function install(s: Setup, id: string) {
  const plan = (await run(s.life.plan({ id }, CONSOLE))).plan;
  return run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
}
const content = (s: Setup, id: string, name: string, by = CONSOLE) =>
  s.h["plugin.content.get"]({ id, kind: "captionStyle", name }, as(by)) as Effect.Effect<PluginContentStyle, FinError>;
const template = (s: Setup, id: string, name: string, by = CONSOLE) =>
  s.h["plugin.content.get"]({ id, kind: "formatTemplate", name }, as(by)) as Effect.Effect<PluginContentTemplate, FinError>;

describe("font catalogs", () => {
  test("pack_fonts_join_the_catalog", async () => {
    const builtin = await catalogIds();
    const a = catalogOf("acme-sans");
    const s = await f.setup({ packages: [fontPack("@acme/fonts", "1.0.0", a.text)] }, options());
    expect(await catalogIds()).toEqual(builtin);

    await install(s, "@acme/fonts");
    expect(await catalogIds()).toEqual([...builtin, "acme-sans"]);
    // Fetched like any catalog file: the pinned SHA-256 is checked.
    const status = await run(fonts.fetch({ entries: ["acme-sans"] }));
    expect(status.files.find((x) => x.entry === "acme-sans")?.cache.kind).toBe("cached");
    expect(existsSync(join(f.serverData, "fonts", sha256(a.bytes)))).toBe(true);

    // Disabling the pack takes its entries out for new pins; the cached bytes stay.
    await run(s.life.disable("@acme/fonts"));
    expect(await catalogIds()).toEqual(builtin);
    expect(existsSync(join(f.serverData, "fonts", sha256(a.bytes)))).toBe(true);
    await run(s.life.enable("@acme/fonts"));
    expect(await catalogIds()).toEqual([...builtin, "acme-sans"]);
    await run(s.life.remove("@acme/fonts", false));
    expect(await catalogIds()).toEqual(builtin);
    expect(existsSync(join(f.serverData, "fonts", sha256(a.bytes)))).toBe(true);
    expect(s.plugins.problems()).toEqual([]);
  });

  test("forbidden_font_catalogs_leave_the_catalog_rpc (8I Task 11c review B3): forbidden after load", async () => {
    const builtin = await catalogIds();
    const s = await f.setup({ packages: [fontPack("@acme/fonts", "1.0.0", catalogOf("acme-sans").text)] }, options());
    let forbidden = false;
    s.plugins.content.useForbidden((kind) => forbidden && kind === "fontCatalogs");
    await install(s, "@acme/fonts");
    // The RPC over this server's fonts and plugins (only what `fonts.catalog` reads).
    const h = mediaHandlers({ fonts, plugins: s.plugins, admin: { control: {} }, guard: (_tag: string, e: unknown) => e } as never);
    const listed = async () => (await run(h["fonts.catalog"]())).entries.map((e) => e.id);
    expect(await listed()).toEqual([...builtin, "acme-sans"]);
    // `managed` forbids the kind after the pack loaded, with no plugin change: the next read leaves it out.
    forbidden = true;
    expect(await listed()).toEqual(builtin);
    forbidden = false;
    expect(await listed()).toEqual([...builtin, "acme-sans"]);
    // `managed` forbids the plugin itself, no kind (review B3): its fonts are served from nowhere.
    let managed: ManagedDoc = {};
    s.plugins.content.useForbidden((kind, id) => managedForbids(managed, kind, id));
    managed = { forbid: { plugins: ["@acme/fonts"] } };
    expect(await listed()).toEqual(builtin);
    managed = { forbid: { plugins: ["@other/fonts"] } };
    expect(await listed()).toEqual([...builtin, "acme-sans"]);
  });

  test("a revoked pack's fonts leave the catalog, and a restart finds the installed packs", async () => {
    const builtin = await catalogIds();
    const a = catalogOf("acme-sans");
    const s = await f.setup({ packages: [fontPack("@acme/fonts", "1.0.0", a.text)] }, options());
    await install(s, "@acme/fonts");
    expect(await catalogIds()).toEqual([...builtin, "acme-sans"]);
    f.publish(s.reg, { advisories: [advisory("@acme/fonts", "1.0.0")] });
    await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    expect(s.tables.installedOne("@acme/fonts")?.state).toBe("revoked");
    expect(await catalogIds()).toEqual(builtin);

    // A new service over the same folders (a restart) merges what is enabled at its start.
    await run(Effect.sync(() => s.tables.setState("@acme/fonts", true, "active", f.now)));
    await run(fonts.setExtraCatalogs([]));
    expect(await catalogIds()).toEqual(builtin);
    const again = f.service(options());
    await run(again.plugins.content.sync());
    expect(await catalogIds()).toEqual([...builtin, "acme-sans"]);
  });

  test("merge_refuses_taken_ids: the plan refuses a built-in id and another pack's file, a clash that slips through leaves the pack out", async () => {
    const builtin = await catalogIds();
    const taken = catalogOf(builtin[0]!, "1");
    const first = catalogOf("acme-one", "2");
    // The same font file under another id: no id clashes, but one file may not be listed twice.
    const twinText = catalogJson([{ id: "acme-twin", bytes: first.bytes, url: server.serve("acme-one.ttf", first.bytes) }]);
    const second = catalogOf("acme-two", "3");
    const s = await f.setup(
      {
        packages: [
          fontPack("@acme/shadow", "1.0.0", taken.text),
          fontPack("@acme/one", "1.0.0", first.text),
          fontPack("@acme/twin", "1.0.0", twinText),
          fontPack("@acme/two", "1.0.0", second.text),
        ],
      },
      options(),
    );

    const refused = await failure(s.life.plan({ id: "@acme/shadow" }, CONSOLE));
    expect(refused?.code).toBe("PLUGIN_MANIFEST_INVALID");
    expect(refused?.details).toMatchObject({ reason: "catalogIdTaken", rule: "catalogIdTaken" });

    await install(s, "@acme/one");
    // Task 12c: the twin is refused when it is planned, no longer installed and left out at sync.
    const twin = await failure(s.life.plan({ id: "@acme/twin" }, CONSOLE));
    expect(twin?.code).toBe("PLUGIN_MANIFEST_INVALID");
    expect(twin?.details).toMatchObject({ reason: "catalogMerge", rule: "unique", path: "/contributes/fontCatalogs/0/file" });
    expect(s.tables.installedFull("@acme/twin")).toBeUndefined();

    // A clash that gets past the plan anyway (here a store file rewritten to the twin's catalog)
    // is left out at sync, and the owner sees it in the list.
    await install(s, "@acme/two");
    const file = join(f.serverData, "plugins", s.tables.installedFull("@acme/two")!.dir, "fonts", "catalog0.json");
    chmodSync(file, 0o644);
    writeFileSync(file, twinText);
    const again = f.service(options());
    await run(fonts.setExtraCatalogs([]));
    await run(again.plugins.content.sync());
    expect(await catalogIds()).toEqual([...builtin, "acme-one"]);
    const problem = { id: "@acme/two", version: "1.0.0", reason: "fontCatalogRejected", code: "FONT_CATALOG_INVALID" };
    expect(again.plugins.problems()).toEqual([problem]);
    expect((await run(again.h["plugin.list"]())).problems).toEqual([problem]);
    // Removing the pack that holds the file lets the other in at the next change.
    await run(again.life.remove("@acme/one", false));
    expect(await catalogIds()).toEqual([...builtin, "acme-twin"]);
    expect(again.plugins.problems()).toEqual([]);
  });

  test("a pack whose files no longer validate is left out and listed", async () => {
    const builtin = await catalogIds();
    const a = catalogOf("acme-sans");
    const s = await f.setup({ packages: [fontPack("@acme/fonts", "1.0.0", a.text)] }, options());
    await install(s, "@acme/fonts");
    const dir = join(f.serverData, "plugins", s.tables.installedFull("@acme/fonts")!.dir, "fonts", "catalog0.json");
    chmodSync(dir, 0o644);
    writeFileSync(dir, "{ not a catalog");
    const again = f.service(options());
    await run(fonts.setExtraCatalogs([]));
    await run(again.plugins.content.sync());
    expect(await catalogIds()).toEqual(builtin);
    expect(again.plugins.problems()).toMatchObject([{ id: "@acme/fonts", reason: "contentInvalid", code: "PLUGIN_MANIFEST_INVALID" }]);
  });
});

describe("families (review H1)", () => {
  test("a_pack_face_named_like_a_builtin_family_is_refused_at_plan", async () => {
    const shadow = catalogOf("acme-shadow");
    const doc = JSON.parse(shadow.text) as { entries: Array<{ family: string; styles: Array<{ file: { faces: Array<{ family: string }> } }> }> };
    doc.entries[0]!.styles[0]!.file.faces[0]!.family = "Inter"; // the built-in entry's family; its faces are "Inter Variable"
    const entryFamily = JSON.parse(shadow.text) as typeof doc;
    entryFamily.entries[0]!.family = "inter"; // any case
    const s = await f.setup(
      {
        packages: [
          fontPack("@acme/shadow", "1.0.0", JSON.stringify(doc)),
          fontPack("@acme/shadow-entry", "1.0.0", JSON.stringify(entryFamily)),
          fontPack("@acme/fine", "1.0.0", catalogOf("acme-fine", "fine").text),
        ],
      },
      options(),
    );
    for (const id of ["@acme/shadow", "@acme/shadow-entry"]) {
      expect((await failure(s.life.plan({ id }, CONSOLE)))?.details, id).toMatchObject({ reason: "catalogIdTaken" });
    }
    await run(s.life.plan({ id: "@acme/fine" }, CONSOLE));
  });
});

describe("what a plan counts (review L4)", () => {
  test("plan_time_merge_counts_disabled_and_revoked_packs", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/fonts", version: "1.0.0", fonts: ["shared-sans"] }, { id: "@beta/fonts", version: "1.0.0", fonts: ["shared-sans"] }] }, options());
    await install(s, "@acme/fonts");
    // Switched off: its entries leave the served catalog, but its ids stay taken for a new plan.
    await run(s.life.disable("@acme/fonts"));
    expect(await catalogIds()).not.toContain("shared-sans");
    expect((await failure(s.life.plan({ id: "@beta/fonts" }, CONSOLE)))?.details).toMatchObject({ reason: "catalogIdTaken" });
    // Revoked: the same. Removing it is what frees them.
    f.publish(s.reg, { advisories: [advisory("@acme/fonts", "1.0.0")] });
    await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    expect(s.tables.installedOne("@acme/fonts")).toMatchObject({ state: "revoked" });
    expect((await failure(s.life.plan({ id: "@beta/fonts" }, CONSOLE)))?.details).toMatchObject({ reason: "catalogIdTaken" });
    await run(s.life.remove("@acme/fonts", false));
    await run(s.life.plan({ id: "@beta/fonts" }, CONSOLE));
  });
});

describe("caption styles", () => {
  test("content_get_returns_style", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/captions", version: "1.2.0", styles: ["punchy", "calm"] }] }, options());
    await install(s, "@acme/captions");
    const got = await run(content(s, "@acme/captions", "punchy"));
    expect(got).toMatchObject({ id: "@acme/captions", version: "1.2.0", kind: "captionStyle", name: "punchy" });
    // The test registry's styles are the built-in `clean` preset named after the style and version.
    expect(got.style).toEqual({ ...presetFile("clean"), name: "punchy 1.2.0" });
    expect("id" in got.style).toBe(false);
    expect((await run(content(s, "@acme/captions", "calm"))).style.name).toBe("calm 1.2.0");
    // Not a name of the pack: what the pack has is in the error.
    const missing = await failure(content(s, "@acme/captions", "loud"));
    expect(missing).toMatchObject({ code: "NOT_FOUND", details: { available: ["punchy", "calm"] } });
    // An agent reads too: it is data the pack ships (the scope table gives it `plugin.read`).
    expect((await run(content(s, "@acme/captions", "calm", AGENT))).name).toBe("calm");
  });

  test("content_get_respects_enabled_state", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/captions", version: "1.0.0", styles: ["punchy"] }, code("@acme/tool", "1.0.0")] }, options());
    expect(await codeOf(content(s, "@acme/captions", "punchy"))).toBe("PLUGIN_NOT_INSTALLED");
    await install(s, "@acme/captions");
    expect((await run(content(s, "@acme/captions", "punchy"))).name).toBe("punchy");

    await run(s.life.disable("@acme/captions"));
    expect(await codeOf(content(s, "@acme/captions", "punchy"))).toBe("PLUGIN_DISABLED");
    await run(s.life.enable("@acme/captions"));
    expect((await run(content(s, "@acme/captions", "punchy"))).name).toBe("punchy");

    // A revoked version serves nothing.
    f.publish(s.reg, { advisories: [advisory("@acme/captions", "1.0.0")] });
    await run(s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    expect(await codeOf(content(s, "@acme/captions", "punchy"))).toBe("PLUGIN_REVOKED");

    // A code plugin has no caption styles.
    const toolPlan = (await run(s.life.plan({ id: "@acme/tool" }, CONSOLE))).plan;
    await run(s.life.install({ planId: toolPlan.planId, digest: toolPlan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(await codeOf(content(s, "@acme/tool", "punchy"))).toBe("NOT_FOUND");
  });

  /** Review L2: one style is parsed, once; the pack's other files and catalogs are not re-read per call. */
  test("content_get_parses_only_the_style_it_serves_and_caches_it", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/captions", version: "1.0.0", styles: ["punchy", "calm"] }] }, options());
    await install(s, "@acme/captions");
    const style = vi.spyOn(s.native, "packStyle");
    const whole = vi.spyOn(s.native, "packContent");
    // A damaged sibling does not matter to a style that is fine …
    const dir = join(f.serverData, "plugins", s.tables.installedFull("@acme/captions")!.dir);
    chmodSync(join(dir, "styles", "calm.json"), 0o644);
    const calm = readFileSync(join(dir, "styles", "calm.json"));
    writeFileSync(join(dir, "styles", "calm.json"), "{ not json");
    const first = await run(content(s, "@acme/captions", "punchy"));
    expect(first.name).toBe("punchy");
    // … and is served from memory the second time, also to another principal.
    expect(await run(content(s, "@acme/captions", "punchy", AGENT))).toEqual(first);
    expect(style).toHaveBeenCalledTimes(1);
    expect(whole).not.toHaveBeenCalled();
    // The damaged one is found when it is asked for (and a failure is not cached).
    expect(await codeOf(content(s, "@acme/captions", "calm"))).toBe("PLUGIN_MANIFEST_INVALID");
    expect(await codeOf(content(s, "@acme/captions", "calm"))).toBe("PLUGIN_MANIFEST_INVALID");
    expect(style).toHaveBeenCalledTimes(3);
    // The enabled state is checked on every call, cached or not.
    await run(s.life.disable("@acme/captions"));
    expect(await codeOf(content(s, "@acme/captions", "punchy"))).toBe("PLUGIN_DISABLED");
    // A pack whose stored files do not validate is not turned on again (#300) …
    expect(await codeOf(s.life.enable("@acme/captions"))).toBe("PLUGIN_MANIFEST_INVALID");
    // … until they are repaired.
    writeFileSync(join(dir, "styles", "calm.json"), calm);
    await run(s.life.enable("@acme/captions"));
    expect((await run(content(s, "@acme/captions", "punchy"))).name).toBe("punchy");
    expect(style).toHaveBeenCalledTimes(3);
  });

  test("a damaged store file serves nothing", async () => {
    const s = await f.setup({ packages: [{ id: "@acme/captions", version: "1.0.0", styles: ["punchy"] }] }, options());
    await install(s, "@acme/captions");
    const file = join(f.serverData, "plugins", s.tables.installedFull("@acme/captions")!.dir, "styles", "punchy.json");
    chmodSync(file, 0o644);
    const style = JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>;
    style.colour = "#fff"; // a key the model would drop
    writeFileSync(file, JSON.stringify(style));
    const e = await failure(content(s, "@acme/captions", "punchy"));
    expect(e).toMatchObject({ code: "PLUGIN_MANIFEST_INVALID", details: { reason: "contentInvalid" } });
  });

  test("the bundled pack serves the built-in presets, and serves nothing once revoked", async () => {
    const root = join(f.tmp, "bundled");
    cpSync(REAL, root, { recursive: true });
    const s = f.service({ ...options(), bundledRoot: root });
    await run(s.plugins.syncBundled());
    for (const name of ["bold", "clean", "punch"]) {
      const got = await run(content(s as unknown as Setup, "@finisher/captions-basic", name));
      expect(got.style).toEqual(presetFile(name));
      expect(got.title).toBeTypeOf("string");
    }
    // The files stop matching the app: revoked, nothing served.
    const style = join(root, "captions-basic", "styles", "bold.json");
    writeFileSync(style, readFileSync(style, "utf8").replace("72.0", "73.0"));
    await run(s.plugins.syncBundled());
    expect(await codeOf(content(s as unknown as Setup, "@finisher/captions-basic", "bold"))).toBe("PLUGIN_BUNDLED_MISMATCH");
  });
});

/** A first-party template file (Task 2's `av1-web`), as a pack would ship it under another name. */
const FIRST_PARTY = fileURLToPath(new URL("../../../resources/plugins/bundled/formats/templates/av1-web.json", import.meta.url));
const templateDoc = (name: string, patch: (t: Record<string, any>) => void = () => {}) => {
  const t = JSON.parse(readFileSync(FIRST_PARTY, "utf8")) as Record<string, any>;
  t.name = name;
  t.title = `Pack ${name}`;
  patch(t);
  return t;
};
const templatePack = (id: string, version: string, ...docs: Array<Record<string, unknown>>) => ({
  id,
  version,
  files: Object.fromEntries(docs.map((d, i) => [`templates/t${i}.json`, JSON.stringify(d, null, 2)])),
  contributes: { formatTemplates: docs.map((_, i) => `templates/t${i}.json`) },
});

describe("format templates (6E Task 2b)", () => {
  test("pack_template_parses_at_install", async () => {
    const s = await f.setup(
      {
        packages: [
          templatePack("@acme/formats", "1.0.0", templateDoc("reel"), templateDoc("square")),
          templatePack("@acme/extra-field", "1.0.0", templateDoc("reel", (t) => (t.pack = "@acme/formats"))),
          templatePack("@acme/backend", "1.0.0", templateDoc("reel"), templateDoc("fast", (t) => (t.video.backend = "svt-av1"))),
          templatePack("@acme/prores", "1.0.0", templateDoc("reel", (t) => (t.video.codec = "proRes"))),
          templatePack("@acme/bounds", "1.0.0", templateDoc("reel", (t) => (t.audio.rate = 44100))),
        ],
      },
      options(),
    );
    await install(s, "@acme/formats");
    expect(s.tables.installedFull("@acme/formats")).toMatchObject({ kind: "content", enabled: true });

    // Each refusal names the entry, the file and the template parser's error.
    const cases: Array<[string, string, string, string]> = [
      ["@acme/extra-field", "/contributes/formatTemplates/0", "templates/t0.json", "unknown field `pack`"],
      ["@acme/backend", "/contributes/formatTemplates/1", "templates/t1.json", "unknown field `backend`"],
      ["@acme/prores", "/contributes/formatTemplates/0", "templates/t0.json", "EXPORT_TEMPLATE_UNSUPPORTED"],
      ["@acme/bounds", "/contributes/formatTemplates/0", "templates/t0.json", "/audio/rate"],
    ];
    for (const [id, path, file, why] of cases) {
      const e = await failure(s.life.plan({ id }, CONSOLE));
      expect(e?.code, id).toBe("PLUGIN_MANIFEST_INVALID");
      expect(e?.details, id).toMatchObject({ reason: "formatTemplate", path, file });
      expect(e?.message, id).toContain(`${file}: `);
      expect(e?.message, id).toContain(why);
      expect(s.tables.installedFull(id), id).toBeUndefined();
    }
  });

  test("pack_template_served", async () => {
    const reel = templateDoc("reel");
    const s = await f.setup(
      { packages: [templatePack("@acme/formats", "1.4.0", reel, templateDoc("square")), { id: "@acme/captions", version: "1.0.0", styles: ["punchy"] }, code("@acme/tool", "1.0.0")] },
      options(),
    );
    expect(await codeOf(template(s, "@acme/formats", "reel"))).toBe("PLUGIN_NOT_INSTALLED");
    await install(s, "@acme/formats");
    const got = await run(template(s, "@acme/formats", "reel"));
    // The parsed template, exactly the file's fields (no extra ones), and the reference that names it.
    expect(got).toEqual({ id: "@acme/formats", version: "1.4.0", kind: "formatTemplate", name: "reel", ref: "@acme/formats:reel", template: reel });
    // An agent reads it too.
    expect((await run(template(s, "@acme/formats", "square", AGENT))).template.title).toBe("Pack square");

    // Not a name of the pack: what it has is in the error. A style name is not a template name.
    const missing = await failure(template(s, "@acme/formats", "story"));
    expect(missing).toMatchObject({ code: "NOT_FOUND", details: { kind: "formatTemplate", available: ["reel", "square"] } });
    await install(s, "@acme/captions");
    expect(await failure(template(s, "@acme/captions", "punchy"))).toMatchObject({ code: "NOT_FOUND", details: { available: [] } });
    expect(await failure(content(s, "@acme/formats", "reel"))).toMatchObject({ code: "NOT_FOUND", details: { kind: "captionStyle", available: [] } });

    // A code plugin has no templates.
    const toolPlan = (await run(s.life.plan({ id: "@acme/tool" }, CONSOLE))).plan;
    await run(s.life.install({ planId: toolPlan.planId, digest: toolPlan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(await failure(template(s, "@acme/tool", "reel"))).toMatchObject({ code: "NOT_FOUND", details: { kind: "formatTemplate" } });

    // A disabled pack serves nothing, and is out of the list.
    expect((await run(s.plugins.content.templates())).map((t) => t.ref)).toEqual(["@acme/formats:reel", "@acme/formats:square"]);
    await run(s.life.disable("@acme/formats"));
    expect(await codeOf(template(s, "@acme/formats", "reel"))).toBe("PLUGIN_DISABLED");
    expect(await run(s.plugins.content.templates())).toEqual([]);
    await run(s.life.enable("@acme/formats"));
    expect((await run(template(s, "@acme/formats", "reel"))).template).toEqual(reel);

    // A store file changed after install serves nothing.
    const file = join(f.serverData, "plugins", s.tables.installedFull("@acme/formats")!.dir, "templates", "t1.json");
    chmodSync(file, 0o644);
    writeFileSync(file, JSON.stringify(templateDoc("square", (t) => (t.video.backend = "x"))));
    expect(await failure(template(s, "@acme/formats", "reel"))).toMatchObject({ code: "PLUGIN_MANIFEST_INVALID", details: { reason: "contentInvalid", file: "templates/t1.json" } });
  });

  test("pack_template_cannot_shadow_first_party", async () => {
    const shadow = templateDoc("av1-web", (t) => (t.video.preset = 4));
    const s = await f.setup({ packages: [templatePack("@acme/formats", "1.0.0", shadow), templatePack("@beta/formats", "2.0.0", templateDoc("av1-web"))] }, options());
    await install(s, "@acme/formats");
    await install(s, "@beta/formats");
    // Each pack's `av1-web` is served under its own reference only, never as the bare name.
    const listed = await run(s.plugins.content.templates());
    expect(listed.map((t) => [t.ref, t.id, t.version, t.template.video.preset])).toEqual([
      ["@acme/formats:av1-web", "@acme/formats", "1.0.0", 4],
      ["@beta/formats:av1-web", "@beta/formats", "2.0.0", 8],
    ]);
    expect(await run(s.plugins.content.templateByRef("@acme/formats:av1-web"))).toMatchObject({ ref: "@acme/formats:av1-web", template: shadow });
    // A bare name goes through the bundled-name step (`plugins/template-names.ts`): it is not a pack reference at all.
    for (const [bad, reason] of [
      ["av1-web", "refShape"],
      ["@acme/formats", "refShape"],
      ["@acme/formats:AV1", "refName"],
      ["@Acme/formats:av1-web", "idPublisher"],
    ] as const) {
      expect(await failure(s.plugins.content.templateByRef(bad)), bad).toMatchObject({ code: "INVALID_OP", details: { reason, ref: bad } });
    }
    // The reference's pack answers 8A's codes.
    expect(await codeOf(s.plugins.content.templateByRef("@other/formats:av1-web"))).toBe("PLUGIN_NOT_INSTALLED");
    await run(s.life.disable("@beta/formats"));
    expect(await codeOf(s.plugins.content.templateByRef("@beta/formats:av1-web"))).toBe("PLUGIN_DISABLED");
  });
});
