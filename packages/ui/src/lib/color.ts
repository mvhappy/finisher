/** A colour in OKLCH: lightness 0..1, chroma, hue in degrees, alpha 0..1. */
export type Oklch = { l: number; c: number; h: number; alpha: number };

/** A colour in sRGB, each channel 0..1. */
export type Srgb = { r: number; g: number; b: number };

function round4(value: number): number {
  return Math.round(value * 10_000) / 10_000;
}

function part(text: string, percentOf: number): number {
  return text.endsWith("%") ? (Number.parseFloat(text) / 100) * percentOf : Number.parseFloat(text);
}

function toLinear(channel: number): number {
  return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
}

function toGamma(channel: number): number {
  const v = channel <= 0.0031308 ? channel * 12.92 : 1.055 * channel ** (1 / 2.4) - 0.055;
  return Math.min(1, Math.max(0, v));
}

function srgbToOklch({ r, g, b }: Srgb): Oklch {
  const lr = toLinear(r);
  const lg = toLinear(g);
  const lb = toLinear(b);
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  const okL = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const okA = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const okB = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  const c = round4(Math.hypot(okA, okB));
  const hue = (Math.atan2(okB, okA) * 180) / Math.PI;
  return { l: round4(okL), c, h: c === 0 ? 0 : round4((hue + 360) % 360), alpha: 1 };
}

/** Reads `oklch(L C H / A)` or a hex colour. Returns undefined for anything else. */
export function parseOklch(value: string): Oklch | undefined {
  const text = value.trim().toLowerCase();
  const fn = /^oklch\(\s*([\d.]+%?)\s+([\d.]+%?)\s+([\d.]+)(?:deg)?\s*(?:\/\s*([\d.]+%?)\s*)?\)$/.exec(text);
  if (fn !== null) {
    const [, l = "0", c = "0", h = "0", alpha] = fn;
    return { l: part(l, 1), c: part(c, 0.4), h: Number.parseFloat(h), alpha: alpha === undefined ? 1 : part(alpha, 1) };
  }
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(text);
  if (hex !== null) {
    const digits = hex[1] ?? "";
    const full = digits.length === 3 ? [...digits].map((d) => d + d).join("") : digits;
    const channel = (at: number) => Number.parseInt(full.slice(at, at + 2), 16) / 255;
    return srgbToOklch({ r: channel(0), g: channel(2), b: channel(4) });
  }
  return undefined;
}

/** Converts to sRGB, clipping colours the sRGB gamut cannot show. */
export function oklchToSrgb({ l, c, h }: Oklch): Srgb {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const l3 = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m3 = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s3 = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return {
    r: toGamma(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3),
    g: toGamma(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3),
    b: toGamma(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.707614701 * s3),
  };
}

/** `#rrggbb` for an sRGB colour. */
export function toHex({ r, g, b }: Srgb): string {
  return `#${[r, g, b].map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("")}`;
}

function luminance(color: Oklch): number {
  const { r, g, b } = oklchToSrgb(color);
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

/** The WCAG 2 contrast ratio of two opaque colours, 1..21. */
export function contrastRatio(a: string, b: string): number | undefined {
  const first = parseOklch(a);
  const second = parseOklch(b);
  if (first === undefined || second === undefined) return undefined;
  const [hi, lo] = [luminance(first), luminance(second)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/**
 * The `--color-*` tokens of a stylesheet, keyed by name without the prefix.
 * A token that points at another (`var(--color-x)`) takes that token's value.
 */
export function readColorTokens(css: string): Record<string, string> {
  const raw: Record<string, string> = {};
  for (const match of css.matchAll(/--color-([a-z0-9-]+):\s*([^;]+);/g)) {
    const [, name, value] = match;
    if (name !== undefined && value !== undefined) raw[name] = value.trim();
  }
  const resolve = (value: string, depth: number): string => {
    const ref = /^var\(--color-([a-z0-9-]+)\)$/.exec(value);
    const target = ref?.[1] === undefined ? undefined : raw[ref[1]];
    return target === undefined || depth > 8 ? value : resolve(target, depth + 1);
  };
  return Object.fromEntries(Object.entries(raw).map(([name, value]) => [name, resolve(value, 0)]));
}
