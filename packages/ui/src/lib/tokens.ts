/**
 * Reads the custom properties of the tokens stylesheet, so figures such as a
 * contrast ratio are computed from the tokens themselves.
 */

/** Which variant of the tokens to read; none is the default dark theme at the default density. */
export type TokenScope = {
  contrast?: "high" | undefined;
  density?: "compact" | undefined;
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

function applies(prelude: string, scope: TokenScope): boolean {
  if (prelude === "@theme" || prelude === ":root") return true;
  if (prelude === ':root[data-contrast="high"]') return scope.contrast === "high";
  if (prelude === '[data-density="compact"]') return scope.density === "compact";
  return false;
}

/**
 * The custom properties of a tokens stylesheet, keyed by name (`--color-ink`):
 * those of `@theme` and `:root`, then those of the variants `scope` names. A
 * later declaration wins, and a token that points at another
 * (`var(--color-x)`) takes that token's value in the same scope.
 */
export function readTokens(css: string, scope: TokenScope = {}): Record<string, string> {
  const raw: Record<string, string> = {};
  for (const { prelude, body } of topLevelBlocks(css)) {
    if (!applies(prelude, scope)) continue;
    for (const [name, value] of declarations(body)) raw[name] = value;
  }
  const resolve = (value: string, depth: number): string => {
    const ref = /^var\((--[a-z0-9-]+)\)$/.exec(value);
    const target = ref?.[1] === undefined ? undefined : raw[ref[1]];
    return target === undefined || depth > 8 ? value : resolve(target, depth + 1);
  };
  return Object.fromEntries(Object.entries(raw).map(([name, value]) => [name, resolve(value, 0)]));
}
