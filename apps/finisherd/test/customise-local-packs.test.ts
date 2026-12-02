// A person's own packs, `@local/user` and `@local/server` (8I Task 7; plugins-first-class §2.3,
// §4.2): validated as the `local` source class, re-read when their files change, content only,
// no link anywhere, and served beside installed packs from the bytes that were validated. The
// fixtures are shaped as production packs (`finisher-plugin.json`, style files without `id`, a
// real format template). Where fin-node's native binary loads, the real `validateManifest(dir,
// "local")` validates them; elsewhere a fake that holds the same rules for what these tests use.

import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Manifest, ValidationReport } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { LocalPacks } from "../src/customise/local-packs.ts";
import { serverPackDir, userPackDir } from "../src/customise/paths.ts";

let sd: string;
beforeEach(() => {
  sd = mkdtempSync(join(tmpdir(), "fin-local-packs-"));
});
afterEach(() => rmSync(sd, { recursive: true, force: true }));

const MANIFEST = "finisher-plugin.json";
const put = (path: string, value: unknown) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, typeof value === "string" ? value : JSON.stringify(value));
};
const repo = (rel: string) => new URL(`../../../${rel}`, import.meta.url);
/** A production style file (the bundled `captions-basic` pack's), no `id`. */
const STYLE = JSON.parse(readFileSync(repo("resources/plugins/bundled/captions-basic/styles/bold.json"), "utf8")) as Record<string, unknown>;
/** A production format template (the bundled `formats` pack's). */
const TEMPLATE = JSON.parse(readFileSync(repo("resources/plugins/bundled/formats/templates/av1-web.json"), "utf8")) as { name: string };

function userPack(contributes: Record<string, unknown>, kind: "content" | "code" = "content", dir = userPackDir(sd)) {
  const requires = [...(contributes.captionStyles === undefined ? [] : ["kind:captionStyles"]), ...(contributes.formatTemplates === undefined ? [] : ["kind:formatTemplates", "field:formatTemplates[].video.encoder"])];
  put(join(dir, MANIFEST), { manifestVersion: 1, id: "@local/user", version: "0.1.0", kind, hostApi: "^1.6", requires, license: "MIT", publisher: { name: "Me" }, messages: "messages", locales: ["en"], contributes });
  put(join(dir, "messages", "en.json"), {});
}

/** The rules the fake holds: the manifest file read, every style a JSON object without `id`, every template an object with a `name`. */
function fakeReport(dir: string): ValidationReport {
  const bad = (message: string): ValidationReport => ({ ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message, details: {} }] });
  let m: Manifest;
  try {
    m = JSON.parse(readFileSync(join(dir, MANIFEST), "utf8")) as Manifest;
  } catch {
    return bad(`${dir}: no ${MANIFEST}`);
  }
  for (const s of m.contributes?.captionStyles ?? []) {
    try {
      const style = JSON.parse(readFileSync(join(dir, s.file), "utf8")) as unknown;
      if (typeof style !== "object" || style === null || Array.isArray(style)) return bad(`${s.file}: a caption style is a JSON object`);
      if ("id" in style) return bad(`${s.file}: a style file has no "id"`);
    } catch (e) {
      return bad(`${s.file}: ${String(e)}`);
    }
  }
  for (const f of m.contributes?.formatTemplates ?? []) {
    try {
      if (typeof (JSON.parse(readFileSync(join(dir, f), "utf8")) as { name?: unknown }).name !== "string") return bad(`${f}: no name`);
    } catch (e) {
      return bad(`${f}: ${String(e)}`);
    }
  }
  return { ok: true, manifest: m };
}

/** fin-node's own validator when its binary loads, else the fake. */
async function productionValidate(): Promise<(dir: string) => Promise<ValidationReport>> {
  try {
    const { validateManifest } = await import("@finisher/fin-node");
    if (typeof validateManifest !== "function") throw new Error("no native validator");
    return async (dir) => JSON.parse(await validateManifest(dir, "local")) as ValidationReport;
  } catch {
    return async (dir) => fakeReport(dir);
  }
}

/** A validator counting its calls: `base` (production by default), or `refuse`'s report over the fake. */
async function validator(refuse?: (m: Manifest) => ValidationReport | undefined, after?: () => void) {
  const base = await productionValidate();
  const calls: string[] = [];
  const validate = async (dir: string): Promise<ValidationReport> => {
    calls.push(dir);
    const m = JSON.parse(readFileSync(join(dir, MANIFEST), "utf8")) as Manifest;
    const report = refuse?.(m) ?? (refuse === undefined ? await base(dir) : { ok: true, manifest: m });
    after?.();
    return report;
  };
  return { calls, validate };
}

/** A test clock past every file's racy window: what the packs read is kept. */
const later = () => 8.64e15;
const packsWith = (v: { validate: (dir: string) => Promise<ValidationReport> }, now: () => number = later) =>
  new LocalPacks({ dirs: { server: serverPackDir(sd), user: userPackDir(sd) }, validate: v.validate, stage: join(sd, "tmp", "local-packs"), now });

describe("the person's packs", () => {
  test("local_pack_revalidated_on_change", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    const v = await validator();
    const packs = packsWith(v);
    const first = await packs.read("user");
    expect("pack" in first && first.pack.facts.definitions).toEqual({ captionStyle: ["bold"] });
    await packs.read("user");
    expect(v.calls).toHaveLength(1);
    // Any file of the pack changing (a style, not only the manifest) validates it again.
    put(join(userPackDir(sd), "styles", "bold.json"), { ...STYLE, color: "#000000" });
    await packs.read("user");
    expect(v.calls).toHaveLength(2);
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }, { name: "calm", file: "styles/bold.json" }], formatTemplates: ["templates/web.json"] });
    put(join(userPackDir(sd), "templates", "web.json"), TEMPLATE);
    const changed = await packs.read("user");
    expect("pack" in changed && changed.pack.facts.definitions).toEqual({ captionStyle: ["bold", "calm"], formatTemplate: [TEMPLATE.name] });
    expect(v.calls).toHaveLength(3);
    // The validator is given a staged copy, never the person's folder, and the copy is removed.
    expect(v.calls.every((d) => !d.startsWith(userPackDir(sd)))).toBe(true);
    // No folder: absent, not a problem.
    expect(await packs.read("server")).toEqual({ absent: true });
  });

  test("local_pack_code_refused", async () => {
    userPack({ commands: [{ name: "go", title: "Go" }] }, "code");
    // The native validator refuses a code plugin from the `local` class: left out, reported.
    const native = await validator((m) => (m.kind === "code" ? { ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: "a local pack is content only; code needs developer mode (--plugin-dir)", details: { path: "/kind", reason: "localContentOnly" } }] } : undefined));
    expect(await packsWith(native).read("user")).toEqual({ problem: { layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("content only") } });
    // And should a validator ever answer one valid, the host still refuses it.
    const lax = await validator(() => undefined);
    expect(await packsWith(lax).read("user")).toEqual({ problem: { layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("content only") } });
  });

  test("local_pack_link_refused", async () => {
    const outside = join(sd, "outside");
    put(join(outside, "bold.json"), STYLE);
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }] });
    // A linked folder inside the pack: the whole pack is left out, the link named.
    symlinkSync(outside, join(userPackDir(sd), "styles"));
    const v = await validator();
    const packs = packsWith(v);
    expect(await packs.read("user")).toEqual({ problem: { layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("styles is a link") } });
    const local = packs.content();
    expect((await Effect.runPromise(Effect.flip(local.get({ id: "@local/user", kind: "captionStyle", name: "bold" })))).code).toBe("PLUGIN_MANIFEST_INVALID");
    // A linked file, and a linked pack folder, likewise.
    rmSync(join(userPackDir(sd), "styles"));
    mkdirSync(join(userPackDir(sd), "styles"));
    symlinkSync(join(outside, "bold.json"), join(userPackDir(sd), "styles", "bold.json"));
    expect(await packs.read("user")).toMatchObject({ problem: { message: expect.stringContaining("styles/bold.json is a link") } });
    const real = join(sd, "elsewhere");
    userPack({ captionStyles: [] }, "content", real);
    mkdirSync(join(sd, "server"), { recursive: true });
    symlinkSync(real, serverPackDir(sd));
    expect(await packs.read("server")).toMatchObject({ problem: { layer: "server", message: expect.stringContaining("the folder is a link") } });
    expect(v.calls).toHaveLength(0);
  });

  test("local_pack_serves_validated_bytes", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }], formatTemplates: ["templates/web.json"] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    put(join(userPackDir(sd), "templates", "web.json"), TEMPLATE);
    // The files change right after validation, before anything is served: what was validated is served.
    const v = await validator(undefined, () => {
      put(join(userPackDir(sd), "styles", "bold.json"), '{"id": "not a style"');
      put(join(userPackDir(sd), "templates", "web.json"), { name: "renamed" });
    });
    const packs = packsWith(v);
    const read = await packs.read("user");
    expect("pack" in read && read.pack.facts.definitions.formatTemplate).toEqual([TEMPLATE.name]);
    // Served from the validated bytes, though the folder now holds others (`readOf` is the read above).
    const { localContent } = await import("../src/customise/local-content.ts");
    const local = localContent(async () => read);
    expect(await Effect.runPromise(local.get({ id: "@local/user", kind: "captionStyle", name: "bold" }))).toMatchObject({ style: STYLE });
    expect(await Effect.runPromise(local.get({ id: "@local/user", kind: "formatTemplate", name: TEMPLATE.name }))).toMatchObject({ template: TEMPLATE });
  });

  test("local_pack_content_reads_styles_and_templates", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }], formatTemplates: ["templates/web.json"] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    put(join(userPackDir(sd), "templates", "web.json"), TEMPLATE);
    const local = packsWith(await validator()).content();
    const style = await Effect.runPromise(local.get({ id: "@local/user", kind: "captionStyle", name: "bold" }));
    // No title in the manifest: none in the answer.
    expect(style).toEqual({ id: "@local/user", version: "0.1.0", kind: "captionStyle", name: "bold", style: STYLE });
    const tpl = await Effect.runPromise(local.get({ id: "@local/user", kind: "formatTemplate", name: TEMPLATE.name }));
    expect(tpl).toEqual({ id: "@local/user", version: "0.1.0", kind: "formatTemplate", name: TEMPLATE.name, ref: `@local/user:${TEMPLATE.name}`, template: TEMPLATE });
    // Not a person's pack, or one that is not there: not served here.
    expect(await Effect.runPromise(local.get({ id: "@acme/brand", kind: "captionStyle", name: "bold" }))).toBeUndefined();
    expect(await Effect.runPromise(local.get({ id: "@local/server", kind: "captionStyle", name: "bold" }))).toBeUndefined();
    // One that does not validate fails, naming why.
    const broken = packsWith(await validator(() => ({ ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: "bad style", details: {} }] }))).content();
    const failed = await Effect.runPromise(Effect.flip(broken.get({ id: "@local/user", kind: "captionStyle", name: "bold" })));
    expect([failed.code, failed.message]).toEqual(["PLUGIN_MANIFEST_INVALID", "bad style"]);
  });

  test("local_pack_styles_served_by_content_get", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json", title: "style.bold" }] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    put(join(userPackDir(sd), "messages", "en.json"), { "style.bold": "Bold" });
    const packs = packsWith(await validator());
    // `fin style add --from @local/user:bold` asks `plugin.content.get` for the style.
    const { makeContent } = await import("../src/plugins/content.ts");
    const none = { installed: () => [], installedFull: () => undefined } as unknown as Parameters<typeof makeContent>[0]["tables"];
    const content = makeContent({ native: {} as Parameters<typeof makeContent>[0]["native"], tables: none });
    content.useLocal(packs.content());
    const got = await Effect.runPromise(content.get({ id: "@local/user", kind: "captionStyle", name: "bold" }));
    expect(got).toEqual({ id: "@local/user", version: "0.1.0", kind: "captionStyle", name: "bold", title: "Bold", style: STYLE });
    const missing = await Effect.runPromise(Effect.flip(content.get({ id: "@local/user", kind: "captionStyle", name: "calm" })));
    expect(missing.code).toBe("NOT_FOUND");
    expect(missing.details).toMatchObject({ available: ["bold"] });
    // A person's pack that is not there is not installed, as before.
    const absent = await Effect.runPromise(Effect.flip(content.get({ id: "@local/server", kind: "captionStyle", name: "bold" })));
    expect(absent.code).toBe("PLUGIN_NOT_INSTALLED");
  });
});
