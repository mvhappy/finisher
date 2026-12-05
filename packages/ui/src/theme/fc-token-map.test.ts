import { describe, expect, it } from "vitest";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import { parseOklch } from "../lib/color.ts";
import { BASE_CSS, TOKENS_CSS } from "../../test/support/stylesheet.ts";
import { readTokens } from "../../test/support/tokens.ts";
import { FC_TOKEN_MAP, type FcTokenTarget } from "./fc-token-map.ts";

const sorted = (names: string[]): string[] => [...names].sort();
const MAP: Record<string, FcTokenTarget> = FC_TOKEN_MAP;
const themeNames = UI_TABLES.themeTokens.map((role) => role.name);
const lockedNames = UI_TABLES.lockedTokens.map((role) => role.name);
const tokens = readTokens(TOKENS_CSS);

const propertiesOf = (names: string[]): string[] =>
  names.flatMap((name) => {
    const target = MAP[name];
    return target !== undefined && "property" in target ? [target.property] : [];
  });
const themedProperties = propertiesOf(themeNames);
const lockedProperties = propertiesOf(lockedNames);

/** Every value the stylesheet gives a custom property, in any block: the default theme and each variant. */
function valuesOf(property: string): string[] {
  const css = TOKENS_CSS.replace(/\/\*[\s\S]*?\*\//g, "");
  return [...css.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;{}]+);/g)].flatMap(([, name, value]) =>
    name === property && value !== undefined ? [value] : [],
  );
}

/** The custom properties a property's values point at with `var()`, followed through, in any variant. */
function reaches(property: string, seen = new Set<string>()): Set<string> {
  for (const value of valuesOf(property)) {
    for (const [, name] of value.matchAll(/var\(\s*(--[a-z0-9-]+)/g)) {
      if (name !== undefined && !seen.has(name)) reaches(name, seen.add(name));
    }
  }
  return seen;
}

describe("the fc token map", () => {
  it("token_map_covers_every_fc_theme_token", () => {
    expect(sorted(Object.keys(MAP).filter((name) => !lockedNames.includes(name)))).toEqual(sorted(themeNames));
  });

  it("locked_tokens_are_marked", () => {
    const marked = Object.entries(MAP)
      .filter(([, target]) => target.locked)
      .map(([name]) => name);
    expect(sorted(marked)).toEqual(sorted(lockedNames));
  });

  it("every_target_is_a_token_or_an_attribute_the_stylesheets_define", () => {
    for (const [name, target] of Object.entries(MAP)) {
      const defined =
        "property" in target
          ? tokens[target.property] !== undefined
          : `${TOKENS_CSS}${BASE_CSS}`.includes(`[${target.attribute}="${target.value}"]`);
      expect(defined, name).toBe(true);
    }
  });

  it("no_two_tokens_share_a_target", () => {
    const targets = Object.values(MAP).map((target) =>
      "property" in target ? target.property : `${target.attribute}=${target.value}`,
    );
    expect(targets.filter((target, at) => targets.indexOf(target) !== at)).toEqual([]);
  });

  it("a_locked_token_is_written_out_in_every_variant", () => {
    expect(lockedProperties).toHaveLength(lockedNames.length);
    for (const property of lockedProperties) {
      const values = valuesOf(property);
      expect(values, property).not.toEqual([]);
      expect(values.filter((value) => value.includes("var(")), property).toEqual([]);
    }
  });

  it("no_themed_token_points_at_a_locked_one_and_no_locked_one_at_a_themed_one", () => {
    for (const property of themedProperties) {
      expect(lockedProperties.filter((locked) => reaches(property).has(locked)), property).toEqual([]);
    }
    for (const property of lockedProperties) {
      expect(themedProperties.filter((themed) => reaches(property).has(themed)), property).toEqual([]);
    }
  });

  it("a_colour_role_maps_onto_a_colour", () => {
    const colourRoles = UI_TABLES.themeTokens.filter((role) => role.kind === "color").map((role) => role.name);
    expect(colourRoles.length).toBeGreaterThan(0);
    for (const name of colourRoles) {
      const target = MAP[name];
      const value = target !== undefined && "property" in target ? tokens[target.property] : undefined;
      expect(parseOklch(value ?? ""), name).toBeDefined();
    }
  });

  it("a_token_names_the_unit_its_fc_value_is_written_in", () => {
    const units: Record<string, string> = { dimension: "px", durationMs: "ms" };
    for (const role of UI_TABLES.themeTokens) {
      const target = MAP[role.name];
      expect(target !== undefined && "unit" in target ? target.unit : undefined, role.name).toBe(units[role.kind]);
    }
  });

  it("a_locked_token_names_the_unit_the_stylesheet_writes_its_value_in", () => {
    // fc gives a locked token no kind: the stylesheet's own value says whether it is a length.
    for (const name of lockedNames) {
      const target = MAP[name];
      const property = target !== undefined && "property" in target ? target.property : "";
      const written = /^-?[\d.]+(px|ms)$/.exec(tokens[property] ?? "")?.[1];
      expect(target !== undefined && "unit" in target ? target.unit : undefined, name).toBe(written);
    }
  });
});
