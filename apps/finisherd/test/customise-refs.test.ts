// The reference grammar as fin-plugin-api reads it (8I Task 8 re-review): `PluginId::parse`,
// `ContentRef::parse`, `check_ref`, `check_alias` and `check_value`'s shapes, ported to one place
// (`customise/refs.ts`) and pinned here against the Rust cases.

import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { describe, expect, test } from "vitest";
import { aliasOk, isPluginId, isQualifiedRef, refOk } from "../src/customise/refs.ts";
import { kernelValueProblem } from "../src/customise/values.ts";

const row = (name: string) => KERNEL_KEYS.find((k) => k.name === name)!;
const PROVIDER = KERNEL_KEYS.find((k) => k.param === "capability")!;

describe("refs.ts: fin-plugin-api's grammar", () => {
  test("plugin_id_grammar: two to 39 and 64 characters, no `--`, no trailing `-`, no device name", () => {
    for (const ok of ["@acme/brand", "@ab/cd", `@a${"b".repeat(38)}/x${"y".repeat(62)}`, "@0a/b-c", "@local/user"]) expect(isPluginId(ok), ok).toBe(true);
    for (const bad of ["@a/b", "@acme/b", "@a/brand", `@a${"b".repeat(39)}/xy`, `@ab/x${"y".repeat(64)}`, "@ac--me/brand", "@acme-/brand", "@-acme/brand", "@Acme/brand", "@con/looks", "@acme/nul", "@acme/LPT1", "acme/brand", "@acme", "@acme/brand/x", "@acme_x/brand"]) {
      expect(isPluginId(bad), bad).toBe(false);
    }
  });

  test("qualified_ref_grammar: a plugin id, `:`, a content name", () => {
    for (const ok of ["@acme/brand:dark", "@ab/cd:x", "@acme/brand:a--b-", `@acme/brand:${"a".repeat(64)}`, "@acme/brand:0"]) expect(isQualifiedRef(ok), ok).toBe(true);
    for (const bad of ["@a/b:x", "@con/looks:dark", "@acme/brand:", "@acme/brand:Dark", `@acme/brand:${"a".repeat(65)}`, "@acme/brand:-x", "@acme/brand", "@assets/theme.json", "@acme/brand:x:y", "bold"]) {
      expect(isQualifiedRef(bad), bad).toBe(false);
    }
  });

  test("check_ref: a qualified id, a bare content name, or the kernel's `preset:<name>` for caption styles", () => {
    for (const ok of ["@acme/brand:dark", "bold", "b-1"]) expect(refOk("theme", ok), ok).toBe(true);
    expect(refOk("captionStyle", "preset:bold")).toBe(true);
    for (const bad of ["theme.json", "", "Bold", "preset:bold", "@a/b:x", "@con/looks:dark", "a b", "../x", "x".repeat(65)]) expect(refOk("theme", bad), bad).toBe(false);
    expect(refOk("captionStyle", "preset:Bold")).toBe(false);
  });

  test("check_alias: a short content name to a qualified target (a bare name is no target)", () => {
    expect(aliasOk("captionStyle", "bold", "@acme/brand:bold")).toBe(true);
    expect(aliasOk("captionStyle", "bold", "preset:bold")).toBe(true);
    for (const bad of ["bold", "@assets/theme.json", "@a/b:x", "", 3]) expect(aliasOk("captionStyle", "bold", bad), String(bad)).toBe(false);
    expect(aliasOk("captionStyle", "Bold", "@acme/brand:bold")).toBe(false);
  });

  test("check_value_shapes: refs, unique ref lists, a provider ref, and exactly {provider, model} for generation", () => {
    const at = (name: string, v: unknown, key = name) => kernelValueProblem(name.startsWith("defaults.provider.") ? PROVIDER : row(name), key, v);
    expect(at("ui.theme", "@acme/brand:dark")).toBeUndefined();
    expect(at("ui.theme", "theme.json")).toBe("invalidValue");
    expect(at("ui.theme", "")).toBe("invalidValue");
    expect(at("ui.theme", "@assets/theme.json")).toBe("invalidValue");
    expect(at("ui.theme", "../theme.json")).toBe("pathValue");
    expect(at("ui.theme", 3)).toBe("invalidValue");
    expect(at("profiles.active", ["@acme/brand:a", "@acme/brand:b"])).toBeUndefined();
    expect(at("profiles.active", ["@acme/brand:a", "@acme/brand:a"])).toBe("invalidValue");
    expect(at("profiles.active", "@acme/brand:a")).toBe("invalidValue");
    expect(at("defaults.provider.matte", "@acme/matte:fast")).toBeUndefined();
    expect(at("defaults.provider.matte", { provider: "@acme/matte:fast", model: "m" })).toBe("invalidValue");
    const gen = "defaults.provider.generate:image";
    expect(at(gen, { provider: "@acme/gen:p", model: "openai/gpt-image-1" })).toBeUndefined();
    expect(at(gen, "@acme/gen:p")).toBe("invalidValue");
    expect(at(gen, { provider: "@acme/gen:p", model: "" })).toBe("invalidValue");
    expect(at(gen, { provider: "@acme/gen:p", model: "m", extra: 1 })).toBe("invalidValue");
    expect(at(gen, { provider: "theme.json", model: "m" })).toBe("invalidValue");
  });
});
