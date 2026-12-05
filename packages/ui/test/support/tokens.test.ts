import { describe, expect, it } from "vitest";
import { readTokens } from "./tokens.ts";

const SHEET = `
/* --color-comment: #fff; is not a token */
@theme {
  --color-ink: #eee;
  --color-ok: var(--color-green);
  --color-green: #0f0;
  --control-sm: 2rem;
  @keyframes wipe {
    from {
      --wdth: 68;
    }
  }
}
:root {
  --gutter: 1rem;
  --control-sm: 2.25rem;
}
:root[data-contrast="high"] {
  --color-ink: #fff;
  --color-green: #afa;
}
[data-density="compact"] {
  --control-sm: 1.5rem;
}
html {
  --color-stray: #123;
}
@media (pointer: coarse) {
  :root {
    --floor: 2.5rem;
  }
}
@media (min-width: 40rem) {
  :root {
    --gutter: 3rem;
  }
}
:lang(zh) {
  --han: sc;
}
:lang(zh-Hant),
:lang(ja) {
  --han: other;
}
`;

/** A token worked out from another: set on the root only, and set again where the density is. */
const DERIVED = `
:root {
  --scale: 1;
  --floor: 1.5rem;
  --root-only: calc(2rem * var(--scale));
}
:root,
[data-density="compact"] {
  --follows: max(var(--floor), calc(2rem * var(--scale)));
}
[data-density="compact"] {
  --scale: 0.8;
}
`;

describe("readTokens", () => {
  it("reads_the_custom_properties_of_the_theme_and_the_root", () => {
    const tokens = readTokens(SHEET);
    expect(tokens["--color-ink"]).toBe("#eee");
    expect(tokens["--gutter"]).toBe("1rem");
  });

  it("a_later_declaration_wins", () => {
    expect(readTokens(SHEET)["--control-sm"]).toBe("2.25rem");
  });

  it("a_variant_applies_only_when_its_scope_is_asked_for", () => {
    expect(readTokens(SHEET)["--color-ink"]).toBe("#eee");
    expect(readTokens(SHEET, { contrast: "high" })["--color-ink"]).toBe("#fff");
    expect(readTokens(SHEET, { contrast: "high" })["--control-sm"]).toBe("2.25rem");
    expect(readTokens(SHEET, { density: "compact" })["--control-sm"]).toBe("1.5rem");
    expect(readTokens(SHEET, { density: "compact" })["--color-ink"]).toBe("#eee");
  });

  it("a_token_that_points_at_another_takes_its_value_in_the_same_scope", () => {
    expect(readTokens(SHEET)["--color-ok"]).toBe("#0f0");
    expect(readTokens(SHEET, { contrast: "high" })["--color-ok"]).toBe("#afa");
  });

  it("skips_comments_nested_blocks_and_other_rules", () => {
    const tokens = readTokens(SHEET);
    expect(tokens["--color-comment"]).toBeUndefined();
    expect(tokens["--wdth"]).toBeUndefined();
    expect(tokens["--color-stray"]).toBeUndefined();
  });

  it("reads_a_theme_block_with_options_a_selector_list_and_either_quote", () => {
    const sheet = `
      @theme inline { --a: 1; }
      :root, :host { --b: 2; }
      :root[data-contrast='high'] { --a: 3; }
      [ data-density = 'compact' ] { --b: 4; }
    `;
    expect(readTokens(sheet)).toEqual({ "--a": "1", "--b": "2" });
    expect(readTokens(sheet, { contrast: "high" })["--a"]).toBe("3");
    expect(readTokens(sheet, { density: "compact" })["--b"]).toBe("4");
  });

  it("a_pointer_media_block_applies_only_under_that_pointer", () => {
    expect(readTokens(SHEET)["--floor"]).toBeUndefined();
    expect(readTokens(SHEET, { pointer: "coarse" })["--floor"]).toBe("2.5rem");
    expect(readTokens(SHEET, { pointer: "coarse" })["--gutter"]).toBe("1rem");
  });

  it("a_language_block_applies_to_that_language_and_its_regions_only", () => {
    expect(readTokens(SHEET)["--han"]).toBeUndefined();
    expect(readTokens(SHEET, { lang: "en" })["--han"]).toBeUndefined();
    expect(readTokens(SHEET, { lang: "zh-CN" })["--han"]).toBe("sc");
    expect(readTokens(SHEET, { lang: "zh-Hant-TW" })["--han"]).toBe("other");
    expect(readTokens(SHEET, { lang: "JA-jp" })["--han"]).toBe("other");
    expect(readTokens(SHEET, { lang: "jam" })["--han"]).toBeUndefined();
  });

  it("a_reference_inside_a_longer_value_is_filled_in", () => {
    expect(readTokens(DERIVED)["--follows"]).toBe("max(1.5rem, calc(2rem * 1))");
  });

  it("a_token_set_on_the_root_keeps_the_roots_value_inside_a_variant_set_on_an_element", () => {
    const compact = readTokens(DERIVED, { density: "compact" });
    expect(compact["--follows"]).toBe("max(1.5rem, calc(2rem * 0.8))");
    expect(compact["--root-only"]).toBe("calc(2rem * 1)");
  });
});
