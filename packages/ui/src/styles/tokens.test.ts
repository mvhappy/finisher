import { describe, expect, it } from "vitest";
import type { TokenScope } from "../lib/tokens.ts";
import { colors, px, ratio, ROOMS, token } from "../../test/support/stylesheet.ts";

/** WCAG 2.2: 1.4.3 text (AA), 1.4.6 text (AAA), 1.4.11 marks that show a state, 2.5.8 target size in CSS px. */
const AA_TEXT = 4.5;
const AAA_TEXT = 7;
const AA_MARK = 3;
const MIN_TARGET_PX = 24;

const HIGH: TokenScope = { contrast: "high" };
const DENSITIES: TokenScope[] = [{}, { density: "compact" }];

/**
 * Colour tokens that never draw text that must be read: surfaces, fills, lines,
 * washes, marks and the colour of text on the primary action (checked against
 * its own fill). Every other colour token is a text role.
 */
const NOT_TEXT =
  /^(transparent|current|screen|room-\d+|field(-readonly)?|fill-disabled|line(-soft|-strong)?|ink-ghost|master-(bright|dim|wash)|on-master|danger-(wash|line)|focus)$/;

function textRoles(scope: TokenScope): string[] {
  return Object.keys(colors(scope)).filter((name) => !NOT_TEXT.test(name));
}

describe("the recorded defects", () => {
  it("disabled_button_text_meets_aa_on_its_fill_and_on_the_surfaces_a_button_sits_on", () => {
    for (const bg of ["fill-disabled", "room-950", "room-900", "room-850", "room-800"]) {
      expect(ratio("ink-disabled", bg), bg).toBeGreaterThanOrEqual(AA_TEXT);
    }
  });

  it("field_hint_meets_aa_on_every_room_surface", () => {
    for (const bg of ROOMS) expect(ratio("hint", bg), bg).toBeGreaterThanOrEqual(AA_TEXT);
  });

  it("field_focus_colour_stands_out_from_the_field_and_from_its_resting_and_hover_borders", () => {
    for (const against of ["field", "line", "line-strong"]) {
      expect(ratio("focus", against), against).toBeGreaterThanOrEqual(AA_MARK);
    }
  });

  it("read_only_field_has_no_well_and_its_text_meets_aa_on_every_room_surface", () => {
    expect(token("--color-field-readonly")).not.toBe(token("--color-field"));
    for (const bg of ROOMS) expect(ratio("ink-readonly", bg), bg).toBeGreaterThanOrEqual(AA_TEXT);
  });

  it("small_button_is_at_least_the_minimum_target_size_at_every_density", () => {
    for (const density of DENSITIES) {
      expect(px("--control-sm", density), JSON.stringify(density)).toBeGreaterThanOrEqual(MIN_TARGET_PX);
    }
  });
});

describe("density", () => {
  it("compact_density_tightens_controls_gaps_and_padding", () => {
    const compact: TokenScope = { density: "compact" };
    for (const name of ["--control-sm", "--control-md", "--control-lg", "--density-gap", "--density-padding"]) {
      expect(px(name, compact), name).toBeLessThan(px(name));
    }
    expect(Number(token("--density-scale", compact))).toBeLessThan(Number(token("--density-scale")));
  });

  it("controls_keep_their_order_of_size_at_every_density", () => {
    for (const density of DENSITIES) {
      expect(px("--control-sm", density)).toBeLessThan(px("--control-md", density));
      expect(px("--control-md", density)).toBeLessThan(px("--control-lg", density));
    }
  });
});

describe("the high-contrast dark variant", () => {
  it("high_contrast_changes_the_text_colours", () => {
    expect(token("--color-ink", HIGH)).not.toBe(token("--color-ink"));
  });

  it("high_contrast_every_text_role_meets_aa_on_every_room_surface", () => {
    const roles = textRoles(HIGH);
    expect(roles).toContain("ink-faint");
    for (const fg of roles) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(AA_TEXT);
    }
  });

  it("high_contrast_reading_text_meets_aaa_on_every_room_surface", () => {
    for (const fg of ["ink", "ink-muted", "hint", "ink-readonly"]) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(AAA_TEXT);
    }
  });

  it("high_contrast_never_lowers_the_contrast_of_a_text_role", () => {
    for (const fg of textRoles(HIGH)) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(ratio(fg, bg));
    }
  });

  it("high_contrast_text_on_the_primary_action_and_on_a_disabled_fill_meets_aa", () => {
    expect(ratio("on-master", "master", HIGH)).toBeGreaterThanOrEqual(AA_TEXT);
    expect(ratio("on-master", "master-bright", HIGH)).toBeGreaterThanOrEqual(AA_TEXT);
    expect(ratio("ink-disabled", "fill-disabled", HIGH)).toBeGreaterThanOrEqual(AA_TEXT);
  });

  it("high_contrast_control_borders_and_the_focus_colour_stand_out_from_every_surface_a_control_sits_on", () => {
    for (const bg of ["room-950", "room-900", "room-850", "room-800"]) {
      expect(ratio("line-strong", bg, HIGH), bg).toBeGreaterThanOrEqual(AA_MARK);
      expect(ratio("focus", bg, HIGH), bg).toBeGreaterThanOrEqual(AA_MARK);
    }
    expect(ratio("focus", "line-strong", HIGH)).toBeGreaterThanOrEqual(AA_MARK);
  });
});

describe("the interface font stack", () => {
  /** System faces that cover a script, by platform: macOS and iOS, Windows, then the Noto face Linux and Android carry. */
  const FACES: Record<string, string[]> = {
    cjk: [
      "PingFang SC", "PingFang TC", "Hiragino Sans", "Apple SD Gothic Neo", "Microsoft YaHei", "Microsoft JhengHei",
      "Yu Gothic", "Meiryo", "Malgun Gothic", "Noto Sans CJK SC", "Noto Sans CJK JP", "Noto Sans CJK KR",
    ],
    arabic: ["Geeza Pro", "SF Arabic", "Segoe UI", "Noto Sans Arabic", "Noto Naskh Arabic"],
    hebrew: ["Arial Hebrew", "SF Hebrew", "Segoe UI", "Noto Sans Hebrew"],
    devanagari: ["Kohinoor Devanagari", "Devanagari Sangam MN", "Nirmala UI", "Noto Sans Devanagari"],
  };

  it("font_stack_names_a_fallback_for_cjk_arabic_hebrew_devanagari", () => {
    const stack = token("--font-sans")
      .split(",")
      .map((family) => family.trim().replace(/^"|"$/g, ""));
    for (const [script, faces] of Object.entries(FACES)) {
      expect(
        stack.filter((family) => faces.includes(family)),
        script,
      ).not.toEqual([]);
    }
    // The brand face leads and a generic family ends the stack, so a missing glyph never leaves the system.
    expect(stack[0]).toBe("Archivo Variable");
    expect(stack.at(-1)).toBe("sans-serif");
  });
});
