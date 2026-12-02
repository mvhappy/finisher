// A person's own packs, `@local/user` and `@local/server` (8I Task 7; plugins-first-class §2.3,
// §4.2): validated as the `local` source class, re-read when their files change, content only,
// and served beside installed packs. The native validator is a fake here (its `local` class is
// fin-plugin-api's, tested in Rust); serving through `plugin.content.get` needs fin-node itself.

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

const put = (path: string, value: unknown) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, JSON.stringify(value));
};
const STYLE = { font: { family: "Inter", size: 64 }, fill: "#ffffff" };

function userPack(contributes: Record<string, unknown>, kind: "content" | "code" = "content") {
  put(join(userPackDir(sd), "plugin.json"), { id: "@local/user", kind, version: "0.1.0", manifestVersion: 1, hostApi: "^1.0", license: "MIT", publisher: { name: "me" }, messages: "messages", contributes });
}

/** The validator's answer for each folder: the manifest as written, or `refuse`'s report. */
function validator(refuse?: (m: Manifest) => ValidationReport | undefined) {
  const calls: string[] = [];
  const validate = async (dir: string): Promise<ValidationReport> => {
    calls.push(dir);
    const m = JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8")) as Manifest;
    return refuse?.(m) ?? { ok: true, manifest: m };
  };
  return { calls, validate };
}

/** A test clock past every file's racy window: what the packs read is kept. */
const later = () => 8.64e15;
const packsWith = (v: ReturnType<typeof validator>, now: () => number = later) => new LocalPacks({ dirs: { server: serverPackDir(sd), user: userPackDir(sd) }, validate: v.validate, now });

describe("the person's packs", () => {
  test("local_pack_revalidated_on_change", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    const v = validator();
    const packs = packsWith(v);
    const first = await packs.read("user");
    expect("pack" in first && first.pack.facts.definitions).toEqual({ captionStyle: ["bold"] });
    await packs.read("user");
    expect(v.calls).toHaveLength(1);
    // Any file of the pack changing (a style, not only the manifest) validates it again.
    put(join(userPackDir(sd), "styles", "bold.json"), { ...STYLE, fill: "#000000" });
    await packs.read("user");
    expect(v.calls).toHaveLength(2);
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }, { name: "calm", file: "styles/bold.json" }], formatTemplates: ["templates/tall.json"] });
    put(join(userPackDir(sd), "templates", "tall.json"), { name: "tall-clip", version: 1 });
    const changed = await packs.read("user");
    expect("pack" in changed && changed.pack.facts.definitions).toEqual({ captionStyle: ["bold", "calm"], formatTemplate: ["tall-clip"] });
    expect(v.calls).toHaveLength(3);
    // No folder: absent, not a problem.
    expect(await packs.read("server")).toEqual({ absent: true });
  });

  test("local_pack_code_refused", async () => {
    userPack({ commands: [{ name: "go", title: "Go" }] }, "code");
    // The native validator refuses a code plugin from the `local` class: left out, reported.
    const native = validator((m) => (m.kind === "code" ? { ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: "a local pack is content only; code needs developer mode (--plugin-dir)", details: { path: "/kind", reason: "localContentOnly" } }] } : undefined));
    expect(await packsWith(native).read("user")).toEqual({ problem: { layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("content only") } });
    // And should a validator ever answer one valid, the host still refuses it.
    expect(await packsWith(validator()).read("user")).toEqual({ problem: { layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("content only") } });
  });

  test("local_pack_content_reads_styles_and_templates", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json" }], formatTemplates: ["templates/tall.json"] });
    put(join(userPackDir(sd), "styles", "bold.json"), STYLE);
    put(join(userPackDir(sd), "templates", "tall.json"), { name: "tall-clip", version: 1 });
    const local = packsWith(validator()).content();
    const style = await Effect.runPromise(local.get({ id: "@local/user", kind: "captionStyle", name: "bold" }));
    // No title in the manifest: none in the answer.
    expect(style).toEqual({ id: "@local/user", version: "0.1.0", kind: "captionStyle", name: "bold", style: STYLE });
    const tpl = await Effect.runPromise(local.get({ id: "@local/user", kind: "formatTemplate", name: "tall-clip" }));
    expect(tpl).toEqual({ id: "@local/user", version: "0.1.0", kind: "formatTemplate", name: "tall-clip", ref: "@local/user:tall-clip", template: { name: "tall-clip", version: 1 } });
    // Not a person's pack, or one that is not there: not served here.
    expect(await Effect.runPromise(local.get({ id: "@acme/brand", kind: "captionStyle", name: "bold" }))).toBeUndefined();
    expect(await Effect.runPromise(local.get({ id: "@local/server", kind: "captionStyle", name: "bold" }))).toBeUndefined();
    // One that does not validate fails, naming why.
    const broken = packsWith(validator(() => ({ ok: false, errors: [{ code: "PLUGIN_MANIFEST_INVALID", message: "bad style", details: {} }] }))).content();
    const failed = await Effect.runPromise(Effect.flip(broken.get({ id: "@local/user", kind: "captionStyle", name: "bold" })));
    expect([failed.code, failed.message]).toEqual(["PLUGIN_MANIFEST_INVALID", "bad style"]);
  });

  test("local_pack_styles_served_by_content_get", async () => {
    userPack({ captionStyles: [{ name: "bold", file: "styles/bold.json", title: "style.bold" }] });
    put(join(userPackDir(sd), "styles", "bold.json"), { id: "ignored", ...STYLE });
    put(join(userPackDir(sd), "messages", "en.json"), { "style.bold": "Bold" });
    const packs = packsWith(validator());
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
