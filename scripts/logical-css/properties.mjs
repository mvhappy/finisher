// check-logical-css.mjs, what is physical in CSS itself: the properties that name a side and the
// values that are one, each with the logical form to write.
export const SIDE = { left: "start", right: "end", l: "s", r: "e", tl: "ss", tr: "se", bl: "es", br: "ee", top: "start", bottom: "end" };

/** The logical property for a physical CSS property, or null. */
export function logicalProperty(name) {
  let m;
  if (name === "left" || name === "right") return `inset-inline-${SIDE[name]}`;
  if ((m = /^(margin|padding|scroll-margin|scroll-padding)-(left|right)$/.exec(name))) return `${m[1]}-inline-${SIDE[m[2]]}`;
  if ((m = /^border-(left|right)(-width|-style|-color)?$/.exec(name))) return `border-inline-${SIDE[m[1]]}${m[2] ?? ""}`;
  if ((m = /^border-(top|bottom)-(left|right)-radius$/.exec(name))) return `border-${SIDE[m[1]]}-${SIDE[m[2]]}-radius`;
  return null;
}

/**
 * Whether a property places a box where it was measured: `left`, `right` and the `inset`
 * shorthand (`top` and `bottom` are read by no rule). A side of margin, padding or border is
 * layout.
 */
export const isPosition = (name) => name === "left" || name === "right" || name === "inset";

/** The properties whose value may be a side, with how the logical value is written. */
const SIDED = /^(text-align|text-align-last|justify-content|justify-items|justify-self)$/;

/** The logical value where `property` takes a side as its value (`text-align: left`), or null. */
export function logicalValue(property, value) {
  if (value !== "left" && value !== "right") return null;
  if (SIDED.test(property)) return SIDE[value];
  if (property === "float" || property === "clear") return `inline-${SIDE[value]}`;
  return null;
}

/**
 * A value cut at the spaces (or at `separator`) outside its parentheses and its quotes. A
 * backslash takes the next character with it, in quotes and outside them: an escaped quote opens
 * and ends none, an escaped separator cuts nothing.
 */
export function pieces(value, separator = /\s/) {
  const out = [];
  let depth = 0;
  let quote = "";
  let piece = "";
  for (let i = 0; i < value.length; i++) {
    const c = value[i];
    if (c === "\\") {
      piece += value.slice(i, i + 2);
      i++;
      continue;
    }
    if (quote !== "") {
      if (c === quote) quote = "";
      piece += c;
      continue;
    }
    if (c === '"' || c === "'") quote = c;
    else if (c === "(") depth++;
    else if (c === ")") depth--;
    if (quote === "" && depth === 0 && separator.test(c)) {
      if (piece !== "") out.push(piece);
      piece = "";
    } else piece += c;
  }
  if (piece !== "") out.push(piece);
  return out;
}

/** The box shorthands: top, right, bottom, left. With four values the second and the fourth are sides. */
const BOX = { inset: ["inset-block", "inset-inline"], margin: ["margin-block", "margin-inline"], padding: ["padding-block", "padding-inline"], "scroll-margin": ["scroll-margin-block", "scroll-margin-inline"], "scroll-padding": ["scroll-padding-block", "scroll-padding-inline"], "border-width": ["border-block-width", "border-inline-width"], "border-style": ["border-block-style", "border-inline-style"], "border-color": ["border-block-color", "border-inline-color"] };
const CORNERS = ["border-start-start-radius", "border-start-end-radius", "border-end-end-radius", "border-end-start-radius"];
/** A radius list as its four corners: top left, top right, bottom right, bottom left. */
const corners = ([a, b = a, c = a, d = b]) => [a, b, c, d];

/**
 * The logical declarations for a four-value shorthand that names its sides, `[property, value]`
 * each, or null: a box whose second and fourth values differ, a radius whose corners do not
 * mirror. `!important` is carried to each.
 */
export function logicalShorthand(property, value) {
  if (value === undefined || (BOX[property] === undefined && property !== "border-radius")) return null;
  const important = /\s*!important\s*$/.exec(value)?.[0].trimStart() ?? "";
  const body = important === "" ? value : value.slice(0, value.lastIndexOf("!"));
  const mark = (v) => (important === "" ? v : `${v} ${important}`);
  if (property === "border-radius") {
    const [across, down] = pieces(body, /\//).map((list) => pieces(list));
    const mirrors = (list) => list === undefined || list.length < 4 || (list[0] === list[1] && list[2] === list[3]);
    if (mirrors(across) && mirrors(down)) return null;
    const [h, v] = [corners(across), down === undefined ? undefined : corners(down)];
    return CORNERS.map((corner, i) => [corner, mark(v === undefined ? h[i] : `${h[i]} ${v[i]}`)]);
  }
  const [top, right, bottom, left, ...rest] = pieces(body);
  if (left === undefined || rest.length > 0 || right === left) return null;
  return [
    [BOX[property][0], mark(`${top} ${bottom}`)],
    [BOX[property][1], mark(`${left} ${right}`)],
  ];
}

/**
 * The value of a `transition` or `transition-property` with each physical property it names made
 * logical, or null when it names none. `logicalOf` says which properties are physical there.
 */
export function logicalTransition(property, value, logicalOf = logicalProperty) {
  if (value === undefined || (property !== "transition" && property !== "transition-property")) return null;
  let changed = false;
  const out = value.replace(/[a-z-]+/g, (word, at) => {
    const logical = /[\w(-]/.test(value[at - 1] ?? " ") ? null : logicalOf(word);
    if (logical === null) return word;
    changed = true;
    return logical;
  });
  return changed ? out : null;
}
