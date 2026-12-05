/**
 * Reads the custom properties of the tokens stylesheet, so figures such as a
 * contrast ratio or a control's height are computed from the tokens themselves.
 */

/** Which variant of the tokens to read; none is the default dark theme at the default density under a fine pointer. */
export type TokenScope = {
  contrast?: "high" | undefined;
  density?: "compact" | undefined;
  pointer?: "coarse" | undefined;
  /** A language tag (`ja`, `zh-Hant-TW`), as in a `lang` attribute. */
  lang?: string | undefined;
};

type Block = { prelude: string; body: string };

/** The stylesheet's top-level blocks, comments removed. */
function topLevelBlocks(css: string): Block[] {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const blocks: Block[] = [];
  let depth = 0;
  let mark = 0;
  let prelude = "";
  for (let at = 0; at < text.length; at += 1) {
    const char = text[at];
    if (char === "{") {
      if (depth === 0) {
        prelude = text.slice(mark, at).trim();
        mark = at + 1;
      }
      depth += 1;
    } else if (char === "}") {
      depth -= 1;
      if (depth === 0) {
        blocks.push({ prelude, body: text.slice(mark, at) });
        mark = at + 1;
      }
    } else if (char === ";" && depth === 0) {
      mark = at + 1;
    }
  }
  return blocks;
}

/** A block's own declarations of custom properties, without those of blocks nested in it. */
function declarations(body: string): [string, string][] {
  let own = "";
  let depth = 0;
  let mark = 0;
  for (let at = 0; at < body.length; at += 1) {
    const char = body[at];
    if (char === "{") {
      if (depth === 0) {
        // A nested block's prelude starts after the last declaration before it.
        own += body.slice(mark, Math.max(body.lastIndexOf(";", at), body.lastIndexOf("}", at)) + 1);
      }
      depth += 1;
    } else if (char === "}") {
      depth -= 1;
      if (depth === 0) mark = at + 1;
    }
  }
  own += body.slice(mark);
  const found: [string, string][] = [];
  for (const match of own.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/g)) {
    const [, name, value] = match;
    if (name !== undefined && value !== undefined) found.push([name, value.trim().replace(/\s+/g, " ")]);
  }
  return found;
}

/** Where a selector's declarations land: on the root element, or on an element inside it that carries the variant. */
type Level = "root" | "element";

const COMPOUND = /^(:root|:host)?((?:\[[^\]]*\]|:lang\([^)]*\))*)$/;
const PART = /\[([a-z-]+)(?:=([^\]]*))?\]|:lang\(([^)]*)\)/g;

function speaks(lang: string | undefined, range: string): boolean {
  if (lang === undefined) return false;
  const tag = lang.toLowerCase();
  const wanted = range.toLowerCase();
  return tag === wanted || tag.startsWith(`${wanted}-`);
}

/**
 * The level one selector applies at in `scope`, or undefined when it does not
 * apply or is not a selector tokens are read from. Spaces and the kind of
 * quote do not matter.
 */
function levelOf(selector: string, scope: TokenScope): Level | undefined {
  const compound = COMPOUND.exec(selector.replace(/\s+/g, "").replace(/'/g, '"'));
  if (compound === null) return undefined;
  const [, root = "", parts = ""] = compound;
  if (root === "" && parts === "") return undefined;
  for (const [, attribute, quoted, range] of parts.matchAll(PART)) {
    if (range !== undefined) {
      if (!speaks(scope.lang, range)) return undefined;
      continue;
    }
    const value = quoted?.replace(/"/g, "");
    const set = attribute === "data-contrast" ? scope.contrast : attribute === "data-density" ? scope.density : undefined;
    if (set === undefined || (value !== undefined && value !== set)) return undefined;
  }
  return root === "" ? "element" : "root";
}

/** A selector list split at its top-level commas. */
function selectors(prelude: string): string[] {
  const list: string[] = [];
  let depth = 0;
  let mark = 0;
  for (let at = 0; at < prelude.length; at += 1) {
    const char = prelude[at];
    if (char === "(" || char === "[") depth += 1;
    else if (char === ")" || char === "]") depth -= 1;
    else if (char === "," && depth === 0) {
      list.push(prelude.slice(mark, at));
      mark = at + 1;
    }
  }
  list.push(prelude.slice(mark));
  return list;
}

/** The declarations that apply in `scope`, in source order, by the level they land at. */
function collect(css: string, scope: TokenScope, into: Record<Level, Record<string, string>>): void {
  for (const { prelude, body } of topLevelBlocks(css)) {
    if (prelude.startsWith("@")) {
      if (/^@theme\b/.test(prelude)) Object.assign(into.root, Object.fromEntries(declarations(body)));
      else if (scope.pointer === "coarse" && /^@media\s*\(\s*pointer\s*:\s*coarse\s*\)$/.test(prelude)) collect(body, scope, into);
      continue;
    }
    const levels = new Set(selectors(prelude).map((selector) => levelOf(selector, scope)));
    for (const level of ["root", "element"] as const) {
      if (levels.has(level)) Object.assign(into[level], Object.fromEntries(declarations(body)));
    }
  }
}

/** Fills in every `var(--x)` of the raw values, looking each name up where the value was declared. */
function resolved(raw: Record<string, string>, inherited: Record<string, string>): Record<string, string> {
  const fill = (value: string, depth: number): string =>
    value.replace(/var\(\s*(--[a-z0-9-]+)\s*\)/g, (whole, name: string) => {
      const own = raw[name];
      if (own !== undefined) return depth > 8 ? whole : fill(own, depth + 1);
      return inherited[name] ?? whole;
    });
  return Object.fromEntries(Object.entries(raw).map(([name, value]) => [name, fill(value, 0)]));
}

/**
 * The custom properties of a tokens stylesheet, keyed by name (`--color-ink`),
 * in the variant `scope` names. Read are `@theme` and `:root` (or `:host`),
 * each with the attributes `data-contrast` and `data-density` and with
 * `:lang()`, alone or in a selector list, and the same inside
 * `@media (pointer: coarse)`; any other rule is skipped. A later declaration
 * wins, and a `var(--x)` takes that token's value.
 *
 * A variant without `:root` in its selector (a density, a language) is read as
 * set on an element inside the root, as a browser computes it: a token
 * declared on the root keeps the value it has there, and only a token declared
 * again on that element sees the element's values.
 */
export function readTokens(css: string, scope: TokenScope = {}): Record<string, string> {
  const raw: Record<Level, Record<string, string>> = { root: {}, element: {} };
  collect(css, scope, raw);
  const root = resolved(raw.root, {});
  return { ...root, ...resolved(raw.element, root) };
}

/**
 * The `--color-*` tokens of a stylesheet, keyed by name without the prefix, in
 * the default theme or in the variant `scope` names. A token that points at
 * another (`var(--color-x)`) takes that token's value.
 */
export function readColorTokens(css: string, scope: TokenScope = {}): Record<string, string> {
  const prefix = "--color-";
  return Object.fromEntries(
    Object.entries(readTokens(css, scope))
      .filter(([name]) => name.startsWith(prefix))
      .map(([name, value]) => [name.slice(prefix.length), value]),
  );
}
