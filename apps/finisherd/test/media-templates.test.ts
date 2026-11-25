// `media.templates` (6E plan Task 15): `fin render --list-templates`. The first-party templates
// then the packs', each with whether this machine's encoders can produce it (the static tables
// without a cached capability answer), and why not.
import type { FormatTemplate } from "@finisher/core-types";
import { templateFind } from "@finisher/fin-node";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { noteOf, templates } from "../src/media/templates.ts";

const first = (name: string): FormatTemplate => {
  const t = templateFind(name);
  if (t === null) throw new Error(`${name} is first-party`);
  return t;
};

describe("media.templates", () => {
  test("templates_list_first_party_then_packs_with_support", async () => {
    const reel: FormatTemplate = { ...first("av1-web"), name: "reel", title: "Reel", version: 2 };
    const packs = () => Effect.succeed([{ id: "@acme/pack", version: "1.0.0", ref: "@acme/pack:reel", template: reel }]);
    const out = await Effect.runPromise(templates({ packs }, {}));
    const names = out.templates.map((t) => t.name);
    expect(names).toEqual(["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p", "av1-web", "@acme/pack:reel"]);
    const by = (n: string) => out.templates.find((t) => t.name === n)!;
    expect(by("av1-web")).toMatchObject({ supported: true, videoCodec: "av1", audioCodec: "opus", templateVersion: 1 });
    expect(by("av1-web").note).toBeUndefined();
    expect(by("@acme/pack:reel")).toMatchObject({ supported: true, title: "Reel", templateVersion: 2, pack: { id: "@acme/pack", version: "1.0.0" } });
    if (process.platform === "linux") {
      for (const n of ["social-9x16-1080p", "master-16x9-1080p", "master-16x9-2160p"]) {
        expect(by(n)).toMatchObject({ supported: false, videoCodec: "h264", note: "needs the codec plugin; try av1-web" });
        expect(by(n).unsupported?.code).toBe("EXPORT_TEMPLATE_UNSUPPORTED");
      }
    }
  });

  test("templates_show_a_software_encoder", async () => {
    // 6E Task 32: `video.encoder: "software"` is listed; `auto` (or absent) is left out.
    const same: FormatTemplate = { ...first("av1-web"), name: "same", title: "Same", video: { ...first("av1-web").video, encoder: "software" } };
    const packs = () => Effect.succeed([{ id: "@acme/pack", version: "1.0.0", ref: "@acme/pack:same", template: same }]);
    const out = await Effect.runPromise(templates({ packs }, {}));
    expect(out.templates.find((t) => t.name === "@acme/pack:same")?.encoder).toBe("software");
    expect(out.templates.find((t) => t.name === "av1-web")?.encoder).toBeUndefined();
  });

  test("templates_note_names_the_fix_otherwise", () => {
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: { offer: "av1-web" } })).toBe("needs the codec plugin; try av1-web");
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: {}, fix: "f" })).toBe("f");
    expect(noteOf({ code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "m", details: {} })).toBe("m");
  });
});
