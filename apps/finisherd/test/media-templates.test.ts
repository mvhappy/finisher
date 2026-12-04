// `media.templates` (6E plan Task 15): `fin render --list-templates`. The packs' templates by
// their qualified ids (P0 Task 8: the kernel lists none of its own; a bare alias beside the ones
// the bundled-name step reaches), each with whether this machine's encoders can produce it (the
// static tables without a cached capability answer), and why not. With `projectId` (8I Task 11a),
// only the packs that project offers.
import type { FormatTemplate } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { noteOf, templates } from "../src/media/templates.ts";
import { packTemplate } from "./support/pack-templates.ts";

const first = (name: string): FormatTemplate => {
  const t = packTemplate(name);
  if (t === null) throw new Error(`${name} is in the formats pack`);
  return t;
};

describe("media.templates", () => {
  test("templates_list_packs_with_support", async () => {
    const reel: FormatTemplate = { ...first("av1-web"), name: "reel", title: "Reel", version: 2 };
    const formats = ["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p", "av1-web"].map((n) => ({ id: "@acme/formats", version: "1.0.0", ref: `@acme/formats:${n}`, template: first(n) }));
    const packs = () => Effect.succeed([{ id: "@acme/pack", version: "1.0.0", ref: "@acme/pack:reel", template: reel }, ...formats]);
    const names = { aliases: () => Effect.succeed(new Map(formats.map((p) => [p.ref, p.template.name] as const))) };
    const out = await Effect.runPromise(templates({ packs, names }, {}));
    expect(out.templates.map((t) => [t.name, t.alias])).toEqual([["@acme/pack:reel", undefined], ...formats.map((p) => [p.ref, p.template.name])]);
    const by = (n: string) => out.templates.find((t) => t.name === n)!;
    expect(by("@acme/formats:av1-web")).toMatchObject({ supported: true, videoCodec: "av1", audioCodec: "opus", templateVersion: 1 });
    expect(by("@acme/formats:av1-web").note).toBeUndefined();
    expect(by("@acme/pack:reel")).toMatchObject({ supported: true, title: "Reel", templateVersion: 2, pack: { id: "@acme/pack", version: "1.0.0" } });
    // With no packs there is nothing to list.
    expect((await Effect.runPromise(templates({}, {}))).templates).toEqual([]);
    if (process.platform === "linux") {
      for (const n of ["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p"]) {
        expect(by(`@acme/formats:${n}`)).toMatchObject({ supported: false, videoCodec: "h264", note: "needs the codec plugin; try av1-web" });
        expect(by(`@acme/formats:${n}`).unsupported?.code).toBe("EXPORT_TEMPLATE_UNSUPPORTED");
      }
    }
  });

  test("templates_narrowed_by_project: a project lists only the packs it offers", async () => {
    const t = first("av1-web");
    const packs = () => Effect.succeed([{ id: "@acme/a", version: "1.0.0", ref: "@acme/a:web", template: t }, { id: "@acme/b", version: "1.0.0", ref: "@acme/b:web", template: t }]);
    const asked: Array<string | undefined> = [];
    // Without a project, the server-wide offer (`managed` alone, Task 11b): none forbids here.
    const offered = (projectId: string | undefined) => Effect.sync(() => (asked.push(projectId), (id: string) => projectId === undefined || id !== "@acme/b"));
    const names = async (req: { projectId?: string }) => (await Effect.runPromise(templates({ packs, offered }, req))).templates.map((x) => x.name);
    expect(await names({ projectId: "01P00000000000000000000001" })).toEqual(["@acme/a:web"]);
    // Without a project, every pack the server offers.
    expect(await names({})).toEqual(["@acme/a:web", "@acme/b:web"]);
    expect(asked).toEqual(["01P00000000000000000000001", undefined]);
  });

  test("templates_show_a_software_encoder", async () => {
    // 6E Task 32: `video.encoder: "software"` is listed; `auto` (or absent) is left out.
    const same: FormatTemplate = { ...first("av1-web"), name: "same", title: "Same", video: { ...first("av1-web").video, encoder: "software" } };
    const packs = () => Effect.succeed([{ id: "@acme/pack", version: "1.0.0", ref: "@acme/pack:same", template: same }]);
    const out = await Effect.runPromise(templates({ packs }, {}));
    expect(out.templates.find((t) => t.name === "@acme/pack:same")?.encoder).toBe("software");
    const plain = await Effect.runPromise(templates({ packs: () => Effect.succeed([{ id: "@acme/pack", version: "1.0.0", ref: "@acme/pack:av1-web", template: first("av1-web") }]) }, {}));
    expect(plain.templates[0]?.encoder).toBeUndefined();
  });

  test("templates_note_names_the_fix_otherwise", () => {
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: { offer: "av1-web" } })).toBe("needs the codec plugin; try av1-web");
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: {}, fix: "f" })).toBe("f");
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: {} })).toBe("m");
  });
});
