// Review L3 of Tasks 10 and 12: `plugin.content.get` has a real success schema, and its result type
// is derived from it.
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { PluginContentGetPayload, PluginContentGetSuccess, type PluginContentStyle, type PluginContentTemplate } from "./plugin-content.ts";

const style = { name: "Default", color: "#ffffff" };
const ok: PluginContentStyle = { id: "@acme/captions", version: "1.0.0", kind: "captionStyle", name: "punchy", title: "Punchy", style: style as PluginContentStyle["style"] };

describe("PluginContentGetSuccess", () => {
  test("decodes_what_the_server_sends_and_refuses_what_it_does_not", () => {
    const decode = Schema.decodeUnknownSync(PluginContentGetSuccess);
    expect(decode(ok)).toEqual(ok);
    const { title: _title, ...untitled } = ok;
    expect(decode(untitled)).toEqual(untitled);
    for (const bad of [{ ...ok, kind: "fontCatalog" }, { ...ok, name: "Not A Name" }, { ...ok, style: "a string" }, { ...ok, id: undefined }, 7, null]) {
      expect(() => decode(bad)).toThrow();
    }
  });
});

// 6E Task 2b: a pack's format template, addressed `@pub/pack:name`.
const template = { name: "reel", version: 1, title: "Reel", container: "mp4" } as unknown as PluginContentTemplate["template"];
const served: PluginContentTemplate = { id: "@acme/formats", version: "1.0.0", kind: "formatTemplate", name: "reel", ref: "@acme/formats:reel", template };

describe("formatTemplate (6E Task 2b)", () => {
  test("the payload takes either kind, and the success is the kind's shape", () => {
    const payload = Schema.decodeUnknownSync(PluginContentGetPayload);
    expect(payload({ id: "@acme/formats", kind: "formatTemplate", name: "reel" })).toEqual({ id: "@acme/formats", kind: "formatTemplate", name: "reel" });
    expect(() => payload({ id: "@acme/formats", kind: "lut", name: "reel" })).toThrow();
    expect(() => payload({ id: "@acme/formats", kind: "formatTemplate", name: "@acme/formats:reel" })).toThrow();
    const decode = Schema.decodeUnknownSync(PluginContentGetSuccess);
    expect(decode(served)).toEqual(served);
    expect(decode(ok)).toEqual(ok);
    for (const bad of [{ ...served, template: undefined }, { ...served, ref: "reel" }, { ...served, kind: "captionStyle" }, { ...served, style: template, template: undefined }]) {
      expect(() => decode(bad)).toThrow();
    }
  });
});
