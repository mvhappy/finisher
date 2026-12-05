import { readFileSync } from "node:fs";
import { contrastRatio, readColorTokens } from "../../src/lib/color.ts";
import { readTokens, type TokenScope } from "../../src/lib/tokens.ts";

/** The tokens stylesheet and the base stylesheet as shipped. */
export const TOKENS_CSS = readFileSync(new URL("../../src/styles/tokens.css", import.meta.url), "utf8");
export const BASE_CSS = readFileSync(new URL("../../src/styles/base.css", import.meta.url), "utf8");

/** The room surfaces, darkest to lightest. */
export const ROOMS = ["room-950", "room-900", "room-850", "room-800", "room-700", "room-600"] as const;

/** One token's value in a scope. Throws when the stylesheet does not define it. */
export function token(name: string, scope: TokenScope = {}): string {
  const value = readTokens(TOKENS_CSS, scope)[name];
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

/** A length token in CSS pixels, at the default 16 px root size. */
export function px(name: string, scope: TokenScope = {}): number {
  const value = token(name, scope);
  const match = /^(-?[\d.]+)(rem|px)$/.exec(value);
  if (match === null) throw new Error(`${name} is not a rem or px length: ${value}`);
  return Number.parseFloat(match[1] ?? "") * (match[2] === "rem" ? 16 : 1);
}
