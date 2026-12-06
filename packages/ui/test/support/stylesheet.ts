import { readFileSync } from "node:fs";
import { contrastRatio } from "../../src/lib/color.ts";
import { FC_TOKEN_MAP, type FcTokenName } from "../../src/theme/fc-token-map.ts";
import { readColorTokens, readTokens, type TokenScope } from "./tokens.ts";

/** The tokens stylesheet and the base stylesheet as shipped. */
export const TOKENS_CSS = readFileSync(new URL("../../src/styles/tokens.css", import.meta.url), "utf8");
export const BASE_CSS = readFileSync(new URL("../../src/styles/base.css", import.meta.url), "utf8");

/** The room surfaces, darkest to lightest. */
export const ROOMS = ["room-950", "room-900", "room-850", "room-800", "room-700", "room-600"] as const;

/**
 * The tokens stylesheet with a theme's values on the root element, where the theme engine sets
 * them: each fc token's value on the custom property the map gives it.
 */
export function themedCss(theme: Partial<Record<FcTokenName, string>>): string {
  const set = Object.entries(theme).map(([name, value]) => {
    const target = FC_TOKEN_MAP[name as FcTokenName];
    if (!("property" in target)) throw new Error(`${name} is an attribute, not a value`);
    return `  ${target.property}: ${value};`;
  });
  return `${TOKENS_CSS}\n:root {\n${set.join("\n")}\n}\n`;
}

/** One token's value in a scope, in the shipped stylesheet or in `css`. Throws when the stylesheet does not define it. */
export function token(name: string, scope: TokenScope = {}, css: string = TOKENS_CSS): string {
  const value = readTokens(css, scope)[name];
  if (value === undefined) throw new Error(`tokens.css does not define ${name}`);
  return value;
}

/** The colour tokens of a scope, keyed without the `--color-` prefix. */
export function colors(scope: TokenScope = {}): Record<string, string> {
  return readColorTokens(TOKENS_CSS, scope);
}

/** The WCAG contrast ratio of two colour tokens in a scope. Throws when either is not an opaque colour. */
export function ratio(fg: string, bg: string, scope: TokenScope = {}): number {
  const value = contrastRatio(token(`--color-${fg}`, scope), token(`--color-${bg}`, scope));
  if (value === undefined) throw new Error(`cannot read ${fg} on ${bg}`);
  return value;
}

/**
 * A CSS length in pixels at the default 16 px root size: `rem` and `px`
 * numbers, `calc()`, `min()`, `max()` and the four operators.
 */
function lengthPx(expression: string): number {
  const parts = expression.match(/(?:calc|min|max)\(|[(),*/]|(?<=\s)[+-](?=\s)|-?(?:\d+\.?\d*|\.\d+)(?:rem|px)?/g) ?? [];
  if (parts.join("") !== expression.replace(/\s+/g, "")) throw new Error(`cannot read the length ${expression}`);
  let at = 0;
  const unit = (): number => {
    const part = parts[at++] ?? "";
    if (part === "(" || part === "calc(") {
      const inner = sum();
      at += 1;
      return inner;
    }
    if (part === "min(" || part === "max(") {
      const of = [sum()];
      while (parts[at] === ",") {
        at += 1;
        of.push(sum());
      }
      at += 1;
      return part === "min(" ? Math.min(...of) : Math.max(...of);
    }
    return Number.parseFloat(part) * (part.endsWith("rem") ? 16 : 1);
  };
  const product = (): number => {
    let value = unit();
    while (parts[at] === "*" || parts[at] === "/") value = parts[at++] === "*" ? value * unit() : value / unit();
    return value;
  };
  function sum(): number {
    let value = product();
    while (parts[at] === "+" || parts[at] === "-") value = parts[at++] === "+" ? value + product() : value - product();
    return value;
  }
  const value = sum();
  if (at !== parts.length || Number.isNaN(value)) throw new Error(`cannot read the length ${expression}`);
  return value;
}

/** A length token in CSS pixels in a scope, worked out from the stylesheet's own expression. */
export function px(name: string, scope: TokenScope = {}): number {
  return lengthPx(token(name, scope));
}

/** The families of a font token in a scope, in order, without their quotes. */
export function families(name: string, scope: TokenScope = {}, css?: string): string[] {
  return token(name, scope, css)
    .split(",")
    .map((family) => family.trim().replace(/^"|"$/g, ""));
}
