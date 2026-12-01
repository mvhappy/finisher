// `@finisher/formats` (P0 Task 8; fc §2.5, §4.4 step 5, Decided here 4, Decision 8): the four
// first-party format templates ship as a bundled content pack, and a bare template name reaches
// them only through the bundled-name step: the one bundled pack that defines the name, built from
// the installed rows at each call (enable and disable need no restart). No kernel fallback hides
// the pack: disabled, a bare name is `NAME_UNQUALIFIED` naming the pack to enable, and a render
// that names none has no default. What is reported is the qualified id. Over fin-node's `Registry`
// and the real `resources/plugins/bundled`.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FormatTemplate, PreflightReport } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { ExportPreflight } from "../src/media/preflight.ts";
import { resolveTemplateRef } from "../src/media/preflight.ts";
import { pickTemplate, templateName } from "../src/media/render.ts";
import { makeTemplateNames } from "../src/plugins/template-names.ts";
import { templates } from "../src/media/templates.ts";
import { CONSOLE, failure, hooks, plugins, run, type Setup } from "./support/plugins-fixture.ts";
import { packTemplate } from "./support/pack-templates.ts";

const f = plugins();
const ROOT = fileURLToPath(new URL("../../..", import.meta.url));
const REAL = join(ROOT, "resources", "plugins", "bundled");
const FORMATS = "@finisher/formats";
const NAMES = ["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p", "av1-web"];

/** A service whose bundled plugins are installed, and the bare-name step over it, as `media/rpc.ts` wires it. */
async function bundled(spec?: object) {
  const s: Setup | ReturnType<typeof f.service> = spec === undefined ? f.service() : await f.setup(spec);
  await run(s.plugins.syncBundled());
  const names = makeTemplateNames(s.plugins.content.definers);
  const resolve = (name: string) => resolveTemplateRef(name, s.plugins.content.templateByRef, names.resolve);
  return { s, names, resolve };
}

const templateDoc = (name: string): FormatTemplate => ({ ...(JSON.parse(readFileSync(join(REAL, "formats", "templates", "av1-web.json"), "utf8")) as FormatTemplate), name, title: `Pack ${name}` });
const templatePack = (id: string, version: string, ...docs: FormatTemplate[]) => ({
  id,
  version,
  files: Object.fromEntries(docs.map((d, i) => [`templates/t${i}.json`, JSON.stringify(d, null, 2)])),
  contributes: { formatTemplates: docs.map((_, i) => `templates/t${i}.json`) },
});
async function install(s: Setup, id: string) {
  const plan = (await run(s.life.plan({ id }, CONSOLE))).plan;
  return run(s.life.install({ planId: plan.planId, digest: plan.digest }, CONSOLE));
}

/** A preflight stub: `unsupported` names the templates this machine cannot produce. */
const preflightOf =
  (unsupported: ReadonlyArray<string> = []) =>
  (t: FormatTemplate): Effect.Effect<ExportPreflight> =>
    Effect.succeed({ report: { refusals: unsupported.includes(t.name) ? [{ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "no", details: {} }] : [], warnings: [] } as unknown as PreflightReport } as ExportPreflight);

describe("the bundled-name step (fc §4.4 step 5)", () => {
  test("bare_template_resolves_to_bundled_pack", async () => {
    const { s, resolve } = await bundled();
    expect(s.tables.installedFull(FORMATS)).toMatchObject({ kind: "content", enabled: true, state: "active", version: "1.0.0" });
    // The real tree has no two bundled packs defining one name (the start check passes).
    await run(s.plugins.content.checkBundledNames());
    for (const name of NAMES) {
      const r = await run(resolve(name));
      expect(r.pack).toEqual({ id: FORMATS, version: "1.0.0" });
      expect(r.template.name).toBe(name);
      expect(templateName(r)).toBe(`${FORMATS}:${name}`);
    }
    // The qualified id resolves to the same template.
    expect(await run(resolve(`${FORMATS}:av1-web`))).toEqual(await run(resolve("av1-web")));
  });

  test("default_pick_goes_through_the_pack", async () => {
    const { resolve } = await bundled();
    const tall = await run(pickTemplate({ tall: true, timeline: "tl1", resolve, preflightOf: preflightOf() }));
    expect(templateName(tall.resolved)).toBe(`${FORMATS}:social-9x16-1080p`);
    expect(tall.picked).toMatchObject({ template: `${FORMATS}:social-9x16-1080p`, wanted: `${FORMATS}:social-9x16-1080p`, reason: "aspect", aspect: "9:16" });
    const wide = await run(pickTemplate({ tall: false, timeline: "tl1", resolve, preflightOf: preflightOf() }));
    expect(wide.picked.template).toBe(`${FORMATS}:master-16x9-1080p`);
    // The aspect's template is not produced here: the fallback, through the pack too.
    const fell = await run(pickTemplate({ tall: true, timeline: "tl1", resolve, preflightOf: preflightOf(["social-9x16-1080p"]) }));
    expect(fell.resolved.pack?.id).toBe(FORMATS);
    expect(fell.picked).toMatchObject({ template: `${FORMATS}:av1-web`, wanted: `${FORMATS}:social-9x16-1080p`, reason: "unsupported" });
  });

  test("report_and_hooks_name_the_qualified_id", async () => {
    // Decided here 4: the name the report, the hooks and `picked` carry is the qualified id;
    // the bare name stays accepted as input.
    const { resolve } = await bundled();
    const r = await run(resolve("av1-web"));
    expect(templateName(r)).toBe(`${FORMATS}:av1-web`);
    expect(r.pack).toEqual({ id: FORMATS, version: "1.0.0" });
  });

  test("list_templates_has_no_first_party_section", async () => {
    const { s, names } = await bundled({ packages: [templatePack("@acme/fmt", "1.0.0", templateDoc("av1-web"), templateDoc("reel"))] });
    await install(s as Setup, "@acme/fmt");
    const out = await run(templates({ packs: s.plugins.content.templates, names }, {}));
    // Every row is a pack's, under its qualified id; the bundled pack's carry their bare alias.
    expect(out.templates.map((t) => [t.name, t.alias ?? null])).toEqual([
      ["@acme/fmt:av1-web", null],
      ["@acme/fmt:reel", null],
      ...NAMES.map((n) => [`${FORMATS}:${n}`, n]),
    ]);
    for (const t of out.templates) expect(t.pack, t.name).toBeDefined();
  });

  test("disabled_pack_bare_name_is_name_unqualified", async () => {
    const { s, resolve } = await bundled();
    await run(s.life.disable(FORMATS));
    const e = await failure(resolve("av1-web"));
    expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "formatTemplate", name: "av1-web", candidates: [`${FORMATS}:av1-web`] } });
    expect(e?.fix).toContain(`enable ${FORMATS}`);
    // No kernel fallback, and no restart to bring it back.
    await run(s.life.enable(FORMATS));
    expect((await run(resolve("av1-web"))).pack?.id).toBe(FORMATS);
    // A name nothing defines is step 6 too, with no candidates.
    expect(await failure(resolve("story"))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "formatTemplate", name: "story", candidates: [] } });
  });

  test("disabled_pack_default_is_no_default", async () => {
    const { s, resolve } = await bundled();
    await run(s.life.disable(FORMATS));
    const e = await failure(pickTemplate({ tall: true, timeline: "tl1", resolve, preflightOf: preflightOf() }));
    expect(e).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "formatTemplate", reason: "noDefault" } });
    expect(e?.details).not.toHaveProperty("name");
    expect(e?.fix).toContain(`enable ${FORMATS}`);
  });

  test("registry_pack_never_takes_a_bare_name", async () => {
    const { s, resolve } = await bundled({ packages: [templatePack("@acme/fmt", "1.0.0", templateDoc("av1-web"))] });
    await install(s as Setup, "@acme/fmt");
    // An installed pack defining `av1-web` changes nothing about what `av1-web` means.
    expect((await run(resolve("av1-web"))).pack?.id).toBe(FORMATS);
    expect((await run(resolve("@acme/fmt:av1-web"))).template.title).toBe("Pack av1-web");
    // With the bundled pack off it is still never the bare name's: both are candidates.
    await run(s.life.disable(FORMATS));
    expect(await failure(resolve("av1-web"))).toMatchObject({ code: "NAME_UNQUALIFIED", details: { candidates: ["@acme/fmt:av1-web", `${FORMATS}:av1-web`] } });
  });

  test("template_names_read_provenance_through_module", () => {
    // Gate 3 holds with the step in place, and the step's files need no allow-list entry.
    const r = spawnSync(process.execPath, [join(ROOT, "scripts", "check-private-door.mjs")], { cwd: ROOT, encoding: "utf8" });
    expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0);
    const allow = JSON.parse(readFileSync(join(ROOT, "scripts", "private-door-allow.json"), "utf8")) as { entries: Array<{ path: string }> };
    const paths = allow.entries.map((e) => e.path);
    for (const p of ["apps/finisherd/src/plugins/template-names.ts", "apps/finisherd/src/media/preflight.ts", "apps/finisherd/src/media/render.ts", "apps/finisherd/src/media/templates.ts", "apps/finisherd/src/plugins/content.ts"]) {
      expect(paths, p).not.toContain(p);
    }
  }, 120_000);

  test("two_bundled_definers_fail_the_start", async () => {
    // "two bundled plugins defining the same local name is a build error" (fc §4.4 step 5).
    const root = join(f.tmp, "bundled");
    cpSync(REAL, root, { recursive: true });
    const extra = join(root, "formats-extra");
    mkdirSync(join(extra, "templates"), { recursive: true });
    writeFileSync(join(extra, "templates", "t0.json"), JSON.stringify(templateDoc("av1-web"), null, 2));
    const manifest = JSON.parse(readFileSync(join(root, "formats", "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
    writeFileSync(join(extra, "finisher-plugin.json"), JSON.stringify({ ...manifest, id: "@finisher/formats-extra", messages: undefined, locales: undefined, contributes: { formatTemplates: ["templates/t0.json"] } }, null, 2));
    const s = f.service({ bundledRoot: root });
    const entry = (dir: string, id: string) => ({ id, version: "1.0.0", treeHash: hooks.treeHash(join(root, dir)) });
    s.native.setBundledForTest(JSON.stringify([entry("captions-basic", "@finisher/captions-basic"), entry("formats", FORMATS), entry("formats-extra", "@finisher/formats-extra")]));
    await run(s.plugins.syncBundled());
    expect(s.tables.installedFull("@finisher/formats-extra")).toMatchObject({ enabled: true });
    const e = await failure(s.plugins.content.checkBundledNames());
    expect(e?.code).toBe("INTERNAL");
    expect(e?.message).toContain("av1-web");
    expect(e?.details).toMatchObject({ kind: "formatTemplate", name: "av1-web", ids: [FORMATS, "@finisher/formats-extra"] });
  });

  test("render_digest_unchanged", async () => {
    // The files moved byte for byte (their SHA-256 before the move), and the template a render
    // takes through the pack is the one the kernel compiled in: no render changes.
    const before: Record<string, string> = {
      "social-9x16-1080p": "ff6dcaafc1a365b6b21446cac72a960629392ea9ad5c73d603900b8682495395",
      "master-16x9-1080p": "51676bb484e91a5a3a789d42b6b2ec71ea6da95da5f13bd08be79b6f659ef06d",
      "master-16x9-2160p": "22fec2364ddf2584e83d0378e5b91dce78b1c83131dc3a061a1b2460367198e8",
      "av1-web": "b1e40c9073457d83c6bcc28b69b40441d585499ba38c936d553d1eb5f12229d3",
    };
    const { resolve } = await bundled();
    for (const name of NAMES) {
      const bytes = readFileSync(join(REAL, "formats", "templates", `${name}.json`));
      expect(createHash("sha256").update(bytes).digest("hex"), name).toBe(before[name]);
      expect((await run(resolve(name))).template, name).toEqual(packTemplate(name));
    }
  });
});
