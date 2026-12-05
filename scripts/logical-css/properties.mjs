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

/** The logical value where `property` takes a side as its value (`text-align: left`), or null. */
export function logicalValue(property, value) {
  if (value !== "left" && value !== "right") return null;
  if (property === "text-align") return SIDE[value];
  if (property === "float" || property === "clear") return `inline-${SIDE[value]}`;
  return null;
}
