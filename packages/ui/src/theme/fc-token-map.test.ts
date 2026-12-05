import { describe, expect, it } from "vitest";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import { parseOklch } from "../lib/color.ts";
import { readTokens } from "../lib/tokens.ts";
import { BASE_CSS, TOKENS_CSS } from "../../test/support/stylesheet.ts";
import { FC_TOKEN_MAP } from "./fc-token-map.ts";

const sorted = (names: string[]): string[] => [...names].sort();
const themeNames = UI_TABLES.themeTokens.map((role) => role.name);
const lockedNames = UI_TABLES.lockedTokens.map((role) => role.name);
const tokens = readTokens(TOKENS_CSS);

describe("the fc token map", () => {
  it("token_map_covers_every_fc_theme_token", () => {
    expect(themeNames).toHaveLength(40);
    expect(sorted(Object.keys(FC_TOKEN_MAP).filter((name) => !lockedNames.includes(name)))).toEqual(sorted(themeNames));
  });

  it("locked_tokens_are_marked", () => {
    const marked = Object.entries(FC_TOKEN_MAP)
      .filter(([, target]) => target.locked)
      .map(([name]) => name);
    expect(sorted(marked)).toEqual(sorted(lockedNames));
  });

  it("every_target_is_a_token_or_an_attribute_the_stylesheets_define", () => {
    for (const [name, target] of Object.entries(FC_TOKEN_MAP)) {
      const defined =
        "property" in target
          ? tokens[target.property] !== undefined
          : `${TOKENS_CSS}${BASE_CSS}`.includes(`[${target.attribute}="${target.value}"]`);
      expect(defined, name).toBe(true);
    }
  });

  it("a_colour_role_maps_onto_a_colour", () => {
    const colourRoles = UI_TABLES.themeTokens.filter((role) => role.kind === "color").map((role) => role.name);
    expect(colourRoles.length).toBeGreaterThan(0);
    for (const name of colourRoles) {
      const target = FC_TOKEN_MAP[name];
      const value = target !== undefined && "property" in target ? tokens[target.property] : undefined;
      expect(parseOklch(value ?? ""), name).toBeDefined();
    }
  });
});
