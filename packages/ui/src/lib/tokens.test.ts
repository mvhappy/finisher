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
});
