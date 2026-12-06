import { describe, expect, it } from "vitest";
import { parseOklch } from "../lib/color.ts";
import { colors, families, px, ratio, ROOMS, themedCss, token } from "../../test/support/stylesheet.ts";
import type { TokenScope } from "../../test/support/tokens.ts";

/** WCAG 2.2: 1.4.3 text (AA), 1.4.6 text (AAA), 1.4.11 marks that show a state, 2.5.8 target size in CSS px. */
const AA_TEXT = 4.5;
const AAA_TEXT = 7;
const AA_MARK = 3;
const MIN_TARGET_PX = 24;
/** This package's own floor for a control under a finger (README, "Touch"). */
const TOUCH_TARGET_PX = 40;

const HIGH: TokenScope = { contrast: "high" };
const THEMES: TokenScope[] = [{}, HIGH];
const DENSITIES: TokenScope[] = [{}, { density: "compact" }];
const CONTROLS = ["--control-sm", "--control-md", "--control-lg"];
/** The surfaces a control sits on. */
const CONTROL_SURFACES = ["room-950", "room-900", "room-850", "room-800"];

/**
 * Colour tokens that never draw text that must be read: surfaces, fills, lines,
 * washes, marks and the colour of text on the primary action (checked against
 * its own fill). Every other colour token is a text role.
 */
const NOT_TEXT =
  /^(transparent|current|screen|room-\d+|hover|clip-(video|audio|caption)|playhead|fill-disabled|line(-soft|-strong)?|ink-ghost|master-(bright|dim|wash)|on-master|danger-(wash|line)|(trust|attribution)-(bg|border)|focus)$/;

function textRoles(scope: TokenScope): string[] {
  return Object.keys(colors(scope)).filter((name) => !NOT_TEXT.test(name));
}

const say = (scope: TokenScope, what: string): string => `${what} ${JSON.stringify(scope)}`;

describe("the recorded defects", () => {
  it("disabled_button_text_meets_aa_on_its_fill_and_on_the_surfaces_a_button_sits_on", () => {
    for (const theme of THEMES) {
      for (const bg of ["fill-disabled", ...CONTROL_SURFACES]) {
        expect(ratio("ink-disabled", bg, theme), say(theme, bg)).toBeGreaterThanOrEqual(AA_TEXT);
      }
    }
  });

  it("every_control_size_is_at_least_40_px_under_a_coarse_pointer_and_24_px_otherwise_at_every_density", () => {
    for (const density of DENSITIES) {
      for (const name of CONTROLS) {
        expect(px(name, { ...density, pointer: "coarse" }), say(density, `${name} coarse`)).toBeGreaterThanOrEqual(TOUCH_TARGET_PX);
        expect(px(name, density), say(density, name)).toBeGreaterThanOrEqual(MIN_TARGET_PX);
      }
    }
  });
});

describe("density", () => {
  const compact: TokenScope = { density: "compact" };

  it("compact_density_scales_controls_gaps_and_padding_by_the_density_scale", () => {
    const scale = Number(token("--density-scale", compact));
    expect(scale).toBeLessThan(Number(token("--density-scale")));
    for (const name of ["--control-gap", "--panel-padding"]) expect(px(name, compact), name).toBeCloseTo(px(name) * scale, 6);
    // A control is scaled too, and stops at the floor.
    const floor = px("--control-floor", compact);
    for (const name of CONTROLS) expect(px(name, compact), name).toBeCloseTo(Math.max(floor, px(name) * scale), 6);
  });

  it("under_a_finger_a_compact_control_stops_at_the_floor_instead_of_its_scaled_size", () => {
    const finger: TokenScope = { ...compact, pointer: "coarse" };
    const floor = px("--control-floor", finger);
    expect(px("--control-sm", compact)).toBeLessThan(floor);
    expect(px("--control-sm", finger)).toBe(floor);
  });

  it("controls_keep_their_order_of_size_at_every_density", () => {
    for (const density of DENSITIES) {
      expect(px("--control-sm", density)).toBeLessThan(px("--control-md", density));
      expect(px("--control-md", density)).toBeLessThan(px("--control-lg", density));
    }
  });
});

describe("focus", () => {
  it("focus_ring_stands_out_from_every_surface_a_control_sits_on_in_both_themes", () => {
    for (const theme of THEMES) {
      for (const bg of CONTROL_SURFACES) expect(ratio("focus", bg, theme), say(theme, bg)).toBeGreaterThanOrEqual(AA_MARK);
    }
  });
});

describe("the shell's own colours", () => {
  it("trust_dialog_and_attribution_text_meets_aa_on_its_own_surface_in_both_themes", () => {
    for (const theme of THEMES) {
      for (const role of ["trust", "attribution"]) {
        expect(ratio(`${role}-fg`, `${role}-bg`, theme), say(theme, role)).toBeGreaterThanOrEqual(AA_TEXT);
      }
    }
  });

  it("a_wash_and_a_line_are_their_colour_at_an_alpha_in_both_themes", () => {
    const pairs = [
      ["master-wash", "master"],
      ["danger-wash", "danger"],
      ["danger-line", "danger"],
    ] as const;
    for (const theme of THEMES) {
      for (const [tint, solid] of pairs) {
        const tinted = parseOklch(token(`--color-${tint}`, theme));
        expect(tinted?.alpha, say(theme, tint)).toBeLessThan(1);
        expect({ ...tinted, alpha: 1 }, say(theme, tint)).toEqual(parseOklch(token(`--color-${solid}`, theme)));
      }
    }
  });
});

describe("the high-contrast dark variant", () => {
  it("high_contrast_every_text_role_meets_aa_on_every_room_surface", () => {
    const roles = textRoles(HIGH);
    expect(roles).toContain("ink-faint");
    for (const fg of roles) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(AA_TEXT);
    }
  });

  it("high_contrast_reading_text_meets_aaa_on_every_room_surface", () => {
    for (const fg of ["ink", "ink-muted", "heading"]) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(AAA_TEXT);
    }
  });

  it("high_contrast_never_lowers_the_contrast_of_a_text_role", () => {
    for (const fg of textRoles(HIGH)) {
      for (const bg of ROOMS) expect(ratio(fg, bg, HIGH), `${fg} on ${bg}`).toBeGreaterThanOrEqual(ratio(fg, bg));
    }
  });

  it("high_contrast_text_on_the_primary_action_meets_aa", () => {
    expect(ratio("on-master", "master", HIGH)).toBeGreaterThanOrEqual(AA_TEXT);
    expect(ratio("on-master", "master-bright", HIGH)).toBeGreaterThanOrEqual(AA_TEXT);
  });

  it("high_contrast_control_borders_stand_out_from_every_surface_a_control_sits_on_and_the_focus_ring_from_them", () => {
    for (const bg of CONTROL_SURFACES) expect(ratio("line-strong", bg, HIGH), bg).toBeGreaterThanOrEqual(AA_MARK);
    expect(ratio("focus", "line-strong", HIGH)).toBeGreaterThanOrEqual(AA_MARK);
  });
});

describe("the interface font stack", () => {
  /** The faces that carry a script on macOS and iOS, on Windows, and the Noto face Linux and Android carry. */
  const FACES: Record<string, Record<"apple" | "windows" | "noto", string[]>> = {
    "chinese, simplified": { apple: ["PingFang SC"], windows: ["Microsoft YaHei"], noto: ["Noto Sans CJK SC"] },
    "chinese, traditional": { apple: ["PingFang TC"], windows: ["Microsoft JhengHei"], noto: ["Noto Sans CJK TC"] },
    japanese: { apple: ["Hiragino Sans"], windows: ["Yu Gothic", "Meiryo"], noto: ["Noto Sans CJK JP"] },
    korean: { apple: ["Apple SD Gothic Neo"], windows: ["Malgun Gothic"], noto: ["Noto Sans CJK KR"] },
    arabic: { apple: ["Geeza Pro", "SF Arabic"], windows: ["Segoe UI"], noto: ["Noto Sans Arabic", "Noto Naskh Arabic"] },
    hebrew: { apple: ["Arial Hebrew", "SF Hebrew"], windows: ["Segoe UI"], noto: ["Noto Sans Hebrew"] },
    devanagari: {
      apple: ["Kohinoor Devanagari", "Devanagari Sangam MN"],
      windows: ["Nirmala UI"],
      noto: ["Noto Sans Devanagari"],
    },
  };
  const facesOf = (script: string): string[] => Object.values(FACES[script] ?? {}).flat();
  /** Every face above that draws Han: the Chinese, Japanese and Korean ones. */
  const HAN = ["chinese, simplified", "chinese, traditional", "japanese", "korean"].flatMap(facesOf);

  it("font_stack_names_a_fallback_for_cjk_arabic_hebrew_devanagari", () => {
    const stack = families("--font-sans");
    for (const [script, platforms] of Object.entries(FACES)) {
      for (const [platform, faces] of Object.entries(platforms)) {
        expect(
          stack.filter((family) => faces.includes(family)),
          `${script}, ${platform}`,
        ).not.toEqual([]);
      }
    }
    // The brand face leads and a generic family ends the stack, so a missing glyph never leaves the system.
    expect(stack[0]).toBe("Archivo Variable");
    expect(stack.at(-1)).toBe("sans-serif");
  });

  it("han_text_takes_the_faces_of_its_own_language_first", () => {
    const first = (lang?: string): string | undefined =>
      families("--font-sans", lang === undefined ? {} : { lang }).find((family) => HAN.includes(family));
    for (const [lang, script] of [
      ["ja", "japanese"],
      ["ko-KR", "korean"],
      ["zh-Hant", "chinese, traditional"],
      ["zh-TW", "chinese, traditional"],
      ["zh-HK", "chinese, traditional"],
    ] as const) {
      expect(facesOf(script), lang).toContain(first(lang));
    }
  });

  it("a_themes_font_leads_the_stack_under_a_language_and_the_languages_faces_follow_it", () => {
    const stack = families("--font-sans", { lang: "ja" }, themedCss({ "font-ui": '"Theme Face"' }));
    expect(stack[0]).toBe("Theme Face");
    expect(stack.find((family) => HAN.includes(family))).toBe("Hiragino Sans");
  });
});
