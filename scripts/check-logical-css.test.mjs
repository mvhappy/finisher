import { test } from "node:test";
import assert from "node:assert/strict";
import { cssFindings, logicalUtility, sourceFindings, violations } from "./check-logical-css.mjs";
import { readFileSync } from "node:fs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

/** What the gate says of one component file: `line: found -> instead`. */
const found = (text, path = "packages/ui/src/components/A.tsx") => sourceFindings(text, path).map((f) => `${f.line}: ${f.found} -> ${f.instead}`);
const css = (text) => cssFindings(text).map((f) => `${f.line}: ${f.found} -> ${f.instead}`);

test("a physical margin, padding or inset utility is refused, naming the logical one", () => {
  assert.equal(logicalUtility("ml-2"), "ms-2");
  assert.equal(logicalUtility("-mr-1.5"), "-me-1.5");
  assert.equal(logicalUtility("pl-[3px]"), "ps-[3px]");
  assert.equal(logicalUtility("pr-(--gap)"), "pe-(--gap)");
  assert.equal(logicalUtility("scroll-ml-4"), "scroll-ms-4");
  assert.equal(logicalUtility("left-0"), "start-0");
  assert.equal(logicalUtility("-right-px"), "-end-px");
  assert.equal(logicalUtility("!left-auto"), "!start-auto");
});

test("a physical alignment, border side or corner is refused, naming the logical one", () => {
  assert.equal(logicalUtility("text-left"), "text-start");
  assert.equal(logicalUtility("text-right"), "text-end");
  assert.equal(logicalUtility("float-right"), "float-end");
  assert.equal(logicalUtility("clear-left"), "clear-start");
  assert.equal(logicalUtility("border-l"), "border-s");
  assert.equal(logicalUtility("border-r-2"), "border-e-2");
  assert.equal(logicalUtility("rounded-l-control"), "rounded-s-control");
  assert.equal(logicalUtility("rounded-tr"), "rounded-se");
  assert.equal(logicalUtility("rounded-bl-panel"), "rounded-es-panel");
});

test("a utility that only starts like a physical one passes, and so does the block axis", () => {
  for (const token of ["border-line", "border-red", "rounded-lg", "rounded-t", "mt-2", "top-0", "inset-x-0", "ms-2", "start-0", "text-start", "placeholder", "left", "right-click", "left-handed", "pr-review"]) {
    assert.equal(logicalUtility(token), null, token);
  }
});

test("variants do not hide a physical utility, a colon inside a variant's brackets included", () => {
  assert.equal(logicalUtility("md:hover:ml-2"), "md:hover:ms-2");
  assert.equal(logicalUtility("data-[orientation=horizontal]:left-0"), "data-[orientation=horizontal]:start-0");
  assert.equal(logicalUtility("has-[a:hover]:pr-1"), "has-[a:hover]:pe-1");
});

test("escape: under an ltr: or rtl: variant a side is meant, so it passes", () => {
  assert.equal(logicalUtility("rtl:text-right"), null);
  assert.equal(logicalUtility("ltr:ml-2"), null);
  assert.equal(logicalUtility("rtl:data-checked:-left-4"), null);
});

test("an arbitrary property is read as CSS: a physical one is refused, any other passes", () => {
  assert.equal(logicalUtility("[margin-left:4px]"), "[margin-inline-start:4px]");
  assert.equal(logicalUtility("sm:[left:0]"), "sm:[inset-inline-start:0]");
  assert.equal(logicalUtility("[text-align:right]"), "[text-align:end]");
  assert.equal(logicalUtility("[clip-path:polygon(0_0,100%_0)]"), null);
  assert.equal(logicalUtility("[--tab-left:0]"), null);
});

test("classes are found wherever a string holds them, each on its own line", () => {
  const text = ['const BASE = "flex gap-1 pl-2";', "export const A = ({ on }) => (", "  <div", "    className={cn(BASE, `absolute", "      left-0 ${on ? 'mr-1' : 'me-1'}`)}", "  />", ");"].join("\n");
  assert.deepEqual(found(text), ["1: pl-2 -> ps-2", "5: left-0 -> start-0", "5: mr-1 -> me-1"]);
});

test("a style is read where one is written: a style attribute, a CSSProperties object, Object.assign and what is set on x.style", () => {
  const text = [
    'const s: CSSProperties = { textAlign: "right", float: "left" };',
    "const base = { left: 0 } satisfies React.CSSProperties;",
    "const frame = { left: 0, marginRight: 1 };",
    "export const A = () => <div style={frame} />;",
    "Object.assign(el.style, { left: x, right: 0 });",
    'el.style.setProperty("margin-left", "4px");',
    'el.style.setProperty("text-align", "left");',
    'el.style.cssText = "left: 0; text-align: right";',
    "export const B = () => <i style={{ textAlign: `left`, borderTopRightRadius: 2 }} />;",
    "export const C = ({ on }) => <i style={on ? { left: 0 } : undefined} />;",
    'el.style.left = "0";',
  ].join("\n");
  assert.deepEqual(found(text), [
    '1: textAlign: "right" -> textAlign: "end"',
    '1: float: "left" -> float: "inline-start"',
    "2: left -> insetInlineStart",
    "3: left -> insetInlineStart",
    "3: marginRight -> marginInlineEnd",
    "5: left -> insetInlineStart",
    "5: right -> insetInlineEnd",
    "6: margin-left -> margin-inline-start",
    '7: text-align: "left" -> text-align: "start"',
    "8: left -> inset-inline-start",
    "8: text-align: right -> text-align: end",
    '9: textAlign: "left" -> textAlign: "start"',
    "9: borderTopRightRadius -> borderStartEndRadius",
    "10: left -> insetInlineStart",
    "11: left -> insetInlineStart",
  ]);
});

test("an object that is no style is not read: a box's numbers, a constant for drawing, what is read from a computed style", () => {
  const text = [
    "const box = { left: rect.left, right: rect.right };",
    "const PAD = { paddingLeft: 12, borderTopRightRadius: 2 };",
    "const { paddingLeft, paddingRight } = getComputedStyle(el);",
    "const { left, right } = el.style;",
    "Object.assign(target, { left: 1 });",
    'map.setProperty("margin-left", 1);',
    'const s: CSSProperties = { insetInlineStart: 0, textAlign: "start", nested: { left: 0 } };',
    'export const A = () => <i style={{ "--tab-left": 1, insetInlineStart: 2, top: 0 }} title={{ left: 0 }} />;',
    'el.style.insetInlineStart = "0";',
  ].join("\n");
  assert.deepEqual(found(text), []);
});

test("escape: a position that is physical on purpose is written at a call to physicalStyle, and its sides, its inset and a transition of them pass there", () => {
  const text = [
    'import { cn, physicalStyle } from "@finisher/ui";',
    "export const A = ({ x, y }) => <i style={physicalStyle({ left: x, top: y })} />;",
    "export const B = ({ on, x }) => <i style={on ? physicalStyle({ right: x } satisfies CSSProperties) : undefined} />;",
    'const at: CSSProperties = physicalStyle({ left: rect.left, top: rect.top, inset: "0 auto 0 0", transition: "left 1s, top 1s" });',
    "Object.assign(el.style, physicalStyle({ left: x }));",
  ].join("\n");
  assert.deepEqual(found(text, "apps/client/src/overlay.tsx"), []);
  const inside = ['import { physicalStyle } from "../lib/physicalStyle.ts";', "export const A = ({ x }) => <i style={physicalStyle({ left: x })} />;"].join("\n");
  assert.deepEqual(found(inside), []);
});

test("physicalStyle exempts only the object written at its call: one built elsewhere, or behind a condition, is read", () => {
  const text = [
    'import { physicalStyle } from "@finisher/ui";',
    "const at = { left: x };",
    "export const A = () => <i style={physicalStyle(at)} />;",
    "export const B = ({ on }) => <i style={physicalStyle(on ? { right: 0 } : {})} />;",
    "export const C = () => <i style={{ left: x, ...physicalStyle({ right: 0 }) }} />;",
  ].join("\n");
  assert.deepEqual(found(text), ["2: left -> insetInlineStart", "4: right -> insetInlineEnd", "5: left -> insetInlineStart"]);
});

test("a call is physicalStyle only by that bare name, imported from the design system: any other call in a style is read", () => {
  const other = [
    'import { physicalStyle } from "@finisher/ui";',
    "export const A = () => <i style={myPhysicalStyle({ left: 1 })} />;",
    "export const B = () => <i style={styles.physicalStyle({ left: 2 })} />;",
    "export const C = () => <i style={merge(base, on ? { right: 3 } : undefined)} />;",
    "Object.assign(el.style, toStyle({ left: 4 }));",
  ].join("\n");
  assert.deepEqual(found(other), ["2: left -> insetInlineStart", "3: left -> insetInlineStart", "4: right -> insetInlineEnd", "5: left -> insetInlineStart"]);
  const use = "export const A = () => <i style={physicalStyle({ left: 1 })} />;";
  const refused = (...lines) => found([...lines, use].join("\n"), "apps/client/src/overlay.tsx");
  assert.deepEqual(refused("const physicalStyle = (style) => style;"), ["2: left -> insetInlineStart"], "a function of the file");
  assert.deepEqual(refused('import { physicalStyle } from "./physicalStyle.ts";'), ["2: left -> insetInlineStart"], "another file of that name");
  assert.deepEqual(refused('import { physicalStyle } from "@acme/ui";'), ["2: left -> insetInlineStart"], "another package");
  assert.deepEqual(refused('import { cn as physicalStyle } from "@finisher/ui";'), ["2: left -> insetInlineStart"], "another export under that name");
  assert.deepEqual(refused('import { physicalStyle as p } from "@finisher/ui";', "export const B = () => <i style={p({ left: 0 })} />;"), ["2: left -> insetInlineStart", "3: left -> insetInlineStart"], "the helper under another name");
});

test("an object given to a call in a style is read the same written there or named from a const of the file; what the file does not write is not", () => {
  const text = [
    "const box = { left: rect.left, right: rect.right };",
    "export const A = () => <i style={toStyle(box)} />;",
    "export const B = () => <i style={toStyle({ left: rect.left })} />;",
    "export const C = ({ rect }) => <i style={toStyle(rect, rect.left)} />;",
  ].join("\n");
  assert.deepEqual(found(text), ["1: left -> insetInlineStart", "1: right -> insetInlineEnd", "3: left -> insetInlineStart"]);
});

test("a name a function over the use declares is not the file's constant: a prop or a parameter of that name is not followed to it", () => {
  const prop = ["const box = { left: 0, right: 0 };", "export const hit = (x) => x > box.left;", "export const A = ({ box }) => <i style={toStyle(box)} />;"].join("\n");
  assert.deepEqual(found(prop), []);
  const other = ["function draw() { const pad = { left: 12 }; return pad; }", "export const A = ({ pad }) => <i style={trackStyle(pad)} />;"].join("\n");
  assert.deepEqual(found(other), []);
});

test("a function's own constant is read where a style under that function is given it, and not under another function", () => {
  const text = [
    "export const A = () => { const at = { left: 0 }; return <i style={toStyle(at)} />; };",
    "function draw() { const pad = { right: 12 }; return pad; }",
    "export const B = () => <i style={toStyle(pad)} />;",
  ].join("\n");
  assert.deepEqual(found(text), ["1: left -> insetInlineStart"]);
});

test("an import of physicalStyle as a type is not the helper: the object at a call by that name is read", () => {
  const use = "export const A = () => <i style={physicalStyle({ left: 1 })} />;";
  assert.deepEqual(found(['import type { physicalStyle } from "@finisher/ui";', use].join("\n")), ["2: left -> insetInlineStart"]);
  assert.deepEqual(found(['import { cn, type physicalStyle } from "@finisher/ui";', use].join("\n")), ["2: left -> insetInlineStart"]);
});

test("under a function's own physicalStyle, a constant or a parameter, a call by that name is not the helper, in a file that imports it too", () => {
  const text = [
    'import { physicalStyle } from "@finisher/ui";',
    "export const A = () => { const physicalStyle = (style) => style; return <i style={physicalStyle({ left: 1 })} />; };",
    "export const B = ({ physicalStyle }) => <i style={physicalStyle({ right: 2 })} />;",
    "export const C = () => <i style={physicalStyle({ left: 3 })} />;",
  ].join("\n");
  assert.deepEqual(found(text), ["2: left -> insetInlineStart", "3: right -> insetInlineEnd"]);
});

test("physicalStyle is for positions: a side of margin, padding or border, their four-value shorthands and their transitions are layout, refused there as anywhere", () => {
  const text = [
    'import { physicalStyle } from "@finisher/ui";',
    "const at: CSSProperties = physicalStyle({ left: rect.left, marginLeft: 1, paddingRight: 2, borderLeftWidth: 1, borderTopLeftRadius: 2 });",
    'export const A = () => <i style={physicalStyle({ inset: "0 auto 0 0", margin: "0 1px 0 2px", padding: "0 1px 0 2px", borderWidth: "0 1px 0 0", borderRadius: "4px 0 0 4px" })} />;',
    'export const B = () => <i style={physicalStyle({ right: 0, transition: "left 1s, margin-left 1s" })} />;',
  ].join("\n");
  assert.deepEqual(found(text), [
    "2: marginLeft -> marginInlineStart",
    "2: paddingRight -> paddingInlineEnd",
    "2: borderLeftWidth -> borderInlineStartWidth",
    "2: borderTopLeftRadius -> borderStartStartRadius",
    '3: margin: "0 1px 0 2px" -> marginBlock: "0 0", marginInline: "2px 1px"',
    '3: padding: "0 1px 0 2px" -> paddingBlock: "0 0", paddingInline: "2px 1px"',
    '3: borderWidth: "0 1px 0 0" -> borderBlockWidth: "0 0", borderInlineWidth: "0 1px"',
    '3: borderRadius: "4px 0 0 4px" -> borderStartStartRadius: "4px", borderStartEndRadius: "0", borderEndEndRadius: "0", borderEndStartRadius: "4px"',
    '4: transition: "left 1s, margin-left 1s" -> transition: "left 1s, margin-inline-start 1s"',
  ]);
});

test("physicalStyle exempts a position's own names, not a side written as a value: an alignment or a float to a side is layout, wherever the call stands", () => {
  const text = [
    'import { physicalStyle } from "@finisher/ui";',
    'export const A = ({ x }) => <i style={physicalStyle({ left: x, textAlign: "left", float: "right", clear: "left" })} />;',
    'const at = physicalStyle({ right: 0, justifyContent: "right" });',
  ].join("\n");
  assert.deepEqual(found(text), ['2: textAlign: "left" -> textAlign: "start"', '2: float: "right" -> float: "inline-end"', '2: clear: "left" -> clear: "inline-start"', '3: justifyContent: "right" -> justifyContent: "end"']);
});

test("a stylesheet's physical properties and values are refused; custom properties, comments and logical ones pass", () => {
  const text = [
    ".a {",
    "  margin-left: 1px; /* padding-right: 2px; */",
    "  left: 0;",
    "  --active-tab-left: 3px;",
    "  inset-inline-start: 0;",
    "  transition-property: left, right;",
    "  text-align: right;",
    "  border-top-left-radius: 2px;",
    "  border-right-color: red;",
    "  /*",
    "  float: left;",
    "  */",
    "  @apply mr-2 me-2;",
    "}",
  ].join("\n");
  assert.deepEqual(css(text), [
    "2: margin-left -> margin-inline-start",
    "3: left -> inset-inline-start",
    "6: transition-property: left, right -> transition-property: inset-inline-start, inset-inline-end",
    "7: text-align: right -> text-align: end",
    "8: border-top-left-radius -> border-start-start-radius",
    "9: border-right-color -> border-inline-end-color",
    "13: mr-2 -> me-2",
  ]);
});

test("a four-value shorthand that names its sides is refused: a box whose left and right differ, a radius whose corners do not mirror", () => {
  const text = [
    ".a {",
    "  inset: 0 auto 0 0;",
    "  margin: 0 4px 0 8px;",
    "  padding: 0 1px 0 2px !important;",
    "  border-width: 0 1px 0 0;",
    "  border-radius: 4px 0 0 4px;",
    "  border-radius: 4px 0 0 4px / 2px;",
    "}",
  ].join("\n");
  assert.deepEqual(css(text), [
    "2: inset: 0 auto 0 0 -> inset-block: 0 0; inset-inline: 0 auto",
    "3: margin: 0 4px 0 8px -> margin-block: 0 0; margin-inline: 8px 4px",
    "4: padding: 0 1px 0 2px !important -> padding-block: 0 0 !important; padding-inline: 2px 1px !important",
    "5: border-width: 0 1px 0 0 -> border-block-width: 0 0; border-inline-width: 0 1px",
    "6: border-radius: 4px 0 0 4px -> border-start-start-radius: 4px; border-start-end-radius: 0; border-end-end-radius: 0; border-end-start-radius: 4px",
    "7: border-radius: 4px 0 0 4px / 2px -> border-start-start-radius: 4px 2px; border-start-end-radius: 0 2px; border-end-end-radius: 0 2px; border-end-start-radius: 4px 2px",
  ]);
});

test("a shorthand that names no side passes: fewer than four values, equal sides, mirrored corners", () => {
  const text = [".a {", "  inset: 0 auto;", "  margin: 0 4px 0 4px;", "  padding: calc(1px + 2px) 0 1px 0;", "  inset: 0 var(--a, 1px 2px) 0 var(--a, 1px 2px);", "  border-radius: 4px 4px 0 0;", "  border-radius: 4px 0;", "  border-color: red blue red blue;", "}"].join("\n");
  assert.deepEqual(css(text), []);
});

test("a transition of a physical property, and justify-content and text-align-last to a side, are refused", () => {
  const text = [".a {", "  transition: left 1s, opacity 1s;", "  justify-content: left;", "  text-align-last: right;", "  justify-self: right;", "  transition: opacity 1s;", "  justify-content: start;", "}"].join("\n");
  assert.deepEqual(css(text), [
    "2: transition: left 1s, opacity 1s -> transition: inset-inline-start 1s, opacity 1s",
    "3: justify-content: left -> justify-content: start",
    "4: text-align-last: right -> text-align-last: end",
    "5: justify-self: right -> justify-self: end",
  ]);
});

test("the same shorthands and transitions are refused as arbitrary utilities and in a style", () => {
  assert.equal(logicalUtility("inset-[0_auto_0_0]"), "top-[0] bottom-[0] start-[0] end-[auto]");
  assert.equal(logicalUtility("md:m-[0_4px_0_8px]"), "md:mt-[0] md:mb-[0] md:ms-[8px] md:me-[4px]");
  assert.equal(logicalUtility("border-[0_1px_0_0]"), "border-t-[0] border-b-[0] border-s-[0] border-e-[1px]");
  assert.equal(logicalUtility("rounded-[4px_0_0_4px]"), "rounded-ss-[4px] rounded-se-[0] rounded-ee-[0] rounded-es-[4px]");
  assert.equal(logicalUtility("[margin:0_4px_0_8px]"), "[margin-block:0_0] [margin-inline:8px_4px]");
  assert.equal(logicalUtility("transition-[left,opacity]"), "transition-[inset-inline-start,opacity]");
  assert.equal(logicalUtility("[justify-content:left]"), "[justify-content:start]");
  for (const token of ["inset-[0_auto]", "m-[0_4px_0_4px]", "rounded-[4px_4px_0_0]", "transition-[opacity]", "border-[0_1px_0_1px]", "border-[#fff]", "p-[calc(1px+2px)]"]) assert.equal(logicalUtility(token), null, token);
  const text = 'export const A = ({ r }) => <i style={{ inset: "0 auto 0 0", borderRadius: `4px 0 0 ${r}px`, transition: "left 1s", justifyContent: "left", margin: "0 4px 0 4px" }} />;';
  assert.deepEqual(found(text), [
    '1: inset: "0 auto 0 0" -> insetBlock: "0 0", insetInline: "0 auto"',
    '1: borderRadius: "4px 0 0 ${r}px" -> borderStartStartRadius: "4px", borderStartEndRadius: "0", borderEndEndRadius: "0", borderEndStartRadius: "${r}px"',
    '1: transition: "left 1s" -> transition: "inset-inline-start 1s"',
    '1: justifyContent: "left" -> justifyContent: "start"',
  ]);
});

test("escape: a stylesheet's rule under [dir] or :dir() says a side is meant, so it passes, nested rules and @apply included", () => {
  const text = ['[dir="rtl"] .a { left: 0; }', ".a:dir(rtl) { margin-left: 2px; }", "[dir=ltr] .b {", "  padding-left: 1px;", "  @apply left-0;", "  .c { right: 0; }", "}", ".d { &:dir( ltr ) { text-align: left; } }"].join("\n");
  assert.deepEqual(css(text), []);
});

test("a rule that is not under [dir] or :dir() is read, also beside one that is and under another dir value", () => {
  const text = ['[dir="rtl"] .a { left: 0; } .b { left: 1px; }', ".c {", "  &:dir(rtl) { right: 0; }", "  right: 2px;", "}", '[dir="auto"] .d { margin-left: 0; }'].join("\n");
  assert.deepEqual(css(text), ["1: left -> inset-inline-start", "4: right -> inset-inline-end", "6: margin-left -> margin-inline-start"]);
});

test("a declaration is read to its semicolon: a four-value inset whose value starts on the next line is refused, on its property's line", () => {
  assert.deepEqual(css(".a {\n  inset:\n    0 auto 0 0;\n}"), ["2: inset: 0 auto 0 0 -> inset-block: 0 0; inset-inline: 0 auto"]);
});

test("a transition list written one item a line is read whole: the physical property in it is refused", () => {
  assert.deepEqual(css(".a {\n  color: red;\n  transition:\n    opacity 1s,\n    left 1s;\n}"), ["3: transition: opacity 1s, left 1s -> transition: opacity 1s, inset-inline-start 1s"]);
});

test("the [dir] escape holds only when every selector of a rule's list carries a direction", () => {
  const text = ['[dir="rtl"] .a,', ".b { left: 0; }", '[dir="rtl"] .c,', ".d:dir(ltr) { right: 0; }"].join("\n");
  assert.deepEqual(css(text), ["2: left -> inset-inline-start"]);
});

test("a direction inside a parenthesised list with a comma does not say the rule is meant: :is(), :where() and :not() with one are read", () => {
  const text = [':is([dir="rtl"] .a, .b) { left: 0; }', ":where(.c:dir(rtl), .d) { right: 0; }", '.e:not([dir="ltr"], .f) { margin-left: 0; }', ':is([dir="rtl"] .g) { left: 0; }'].join("\n");
  assert.deepEqual(css(text), ["1: left -> inset-inline-start", "2: right -> inset-inline-end", "3: margin-left -> margin-inline-start"]);
});

test("a comma inside quotes does not split a selector: the rule's one selector carries its direction", () => {
  assert.deepEqual(css('[dir="rtl"] [data-x="a,b"] { left: 0; }\n[dir="rtl"] [data-y=\'c,d\'] { right: 0; }'), []);
});

test("an escaped quote outside quotes opens none: the selector after it is still cut from the list, and read", () => {
  const text = [String.raw`[dir=rtl] .it\'s, .c { left: 0; }`, String.raw`[dir=rtl] .a\"b, .d { right: 0; }`].join("\n");
  assert.deepEqual(css(text), ["1: left -> inset-inline-start", "2: right -> inset-inline-end"]);
});

test("an escaped quote before a parenthesised list opens none either: a direction inside the list is not the selector's", () => {
  assert.deepEqual(css(String.raw`.it\'s :is([dir=rtl] .a, .b) { left: 0; }`), ["1: left -> inset-inline-start"]);
});

test("an escaped comma cuts no selector and makes no list: the one selector carries its direction", () => {
  const text = [String.raw`[dir=rtl] .a\,b { left: 0; }`, String.raw`:is([dir=rtl] .c\,d) { right: 0; }`].join("\n");
  assert.deepEqual(css(text), []);
});

test("an escaped quote inside quotes does not end them: the comma after it is quoted still, and splits no selector", () => {
  assert.deepEqual(css(String.raw`[dir="rtl"] [data-x="a\",\"b"] { left: 0; }`), []);
});

test("a comma inside quotes makes no list of a parenthesised selector: its direction is the selector's", () => {
  assert.deepEqual(css(':is([dir="rtl"] [data-x="a,b"]) { left: 0; }'), []);
});

// The escaped quote outside the quotes ends what a wrong reading of the one inside would have left open.
test("an escaped quote inside quotes in parentheses does not end them: the comma after it makes no list", () => {
  assert.deepEqual(css(String.raw`:is([dir="rtl"] [data-x="a\",b"] .c\"d) { left: 0; }`), []);
});

test("tripwire: every named spacing value of the design system's tokens is one the gate reads after a physical utility", () => {
  // A token `--spacing-gutter` makes `ml-gutter` a utility, and the gate reads only the values it knows.
  const tokens = readFileSync(new URL("../packages/ui/src/styles/tokens.css", import.meta.url), "utf8");
  const unknown = [...tokens.matchAll(/--spacing-([A-Za-z][\w-]*)\s*:/g)].map((m) => m[1]).filter((name) => logicalUtility(`ml-${name}`) === null);
  assert.deepEqual(unknown, [], `teach the gate these spacing names: add them to VALUE in scripts/logical-css/utilities.mjs, with a row, so that "ml-<name>" is refused`);
});

const CLOSING = [
  "LOGICAL_CSS: layout mirrors for right-to-left languages (sp9 spec §11.1), so write the logical form. Where one side is meant in both directions, say so:" +
    ' an ltr: or rtl: variant on a utility (in @apply too: "@apply ltr:left-0 rtl:left-0"), or a [dir="rtl"] or :dir(rtl) selector in a stylesheet; to centre, "inset-x-0 mx-auto" names no side.',
  'LOGICAL_CSS: every string of a source file is read as classes, so a string that only looks like one ("left-1" as an id) takes another name.' +
    " A style has two ways out: for layout, the logical property the finding names; for a position measured in pixels of the viewport or of a video frame, which does not mirror," +
    " the object written at a call to physicalStyle of @finisher/ui: style={physicalStyle({ left: x, top: y })}." +
    " Only left, right, top, bottom, inset and a transition of them pass there: a side of margin, padding or border is layout." +
    " An object among the arguments of any other call in a style is read as a style, written there or named from a const of the file:" +
    " give a function that makes a style what was measured (toStyle(rect)), not an object that names sides.",
];

const CLEAN = { "packages/ui/src/components/A.tsx": 'export const A = () => <div className="ms-2 text-start" />;\n' };

test("only the client and the design system are read, and never their tests", () => {
  const root = fixtureRoot({
    ...CLEAN,
    "apps/client/src/pane.tsx": 'export const P = () => <div className="ml-1" />;\n',
    "apps/client/src/pane.test.tsx": 'render(<div className="ml-2" />);\n',
    "apps/client/src/app.css": ".a { padding-left: 1px; }\n",
    "apps/finisherd/src/http/page.ts": 'export const page = `<div class="ml-3">`;\n',
    "packages/preview/src/overlay.css": ".b { left: 0; }\n",
  });
  assert.deepEqual(violations(root).filter((v) => !v.startsWith("LOGICAL_CSS:")), [
    'apps/client/src/app.css:1: LOGICAL_CSS: "padding-left" is physical: write "padding-inline-start"',
    'apps/client/src/pane.tsx:1: LOGICAL_CSS: "ml-1" is physical: write "ms-1"',
  ]);
});

test("the gate fails with the file, the line, the rule and what to write instead; a logical tree passes", () => {
  const bad = runGate("./check-logical-css.mjs", ["--root", fixtureRoot({ "packages/ui/src/components/Dialog.tsx": 'export const D = () => (\n  <div className="fixed left-1/2 -translate-x-1/2" />\n);\n' })]);
  assert.equal(bad.code, 1);
  assert.equal(
    bad.out,
    [
      'packages/ui/src/components/Dialog.tsx:2: LOGICAL_CSS: "left-1/2" is physical: write "start-1/2", or centre without a side (below)',
      ...CLOSING,
      "",
    ].join("\n"),
  );
  const good = runGate("./check-logical-css.mjs", ["--root", fixtureRoot(CLEAN)]);
  assert.deepEqual(good, { code: 0, out: "" });
});

test("a physical side in a style is refused, and the closing line names both ways out: a logical property for layout, physicalStyle for a measured position", () => {
  const out = violations(fixtureRoot({ "apps/client/src/overlay.tsx": "export const A = ({ x }) => <i style={{ left: x }} />;\n" }));
  assert.deepEqual(out, ['apps/client/src/overlay.tsx:1: LOGICAL_CSS: "left" is physical: write "insetInlineStart"', ...CLOSING]);
});

test("a constant refused for the call it is given to says which: the finding names the call (a call, where its callee is no dotted name) and its line, the nearest one", () => {
  const out = violations(
    fixtureRoot({
      "apps/client/src/overlay.tsx": "const box = { left: 0 };\nexport const A = () => <i style={toStyle(box)} />;\n",
      "apps/client/src/pick.tsx": "const box = { left: 0 };\nexport const C = () => <i style={styles[0](box)} />;\n",
      "apps/client/src/rows.tsx": "const options = { right: 8 };\nconst rows = lib.useRows(options);\nexport const B = () => <i style={rowStyle(rows)} />;\n",
    }),
  );
  assert.deepEqual(out.slice(0, 3), [
    'apps/client/src/overlay.tsx:1: LOGICAL_CSS: "left" is physical: write "insetInlineStart" (a style because line 2 gives it to toStyle(...))',
    'apps/client/src/pick.tsx:1: LOGICAL_CSS: "left" is physical: write "insetInlineStart" (a style because line 2 gives it to a call)',
    'apps/client/src/rows.tsx:1: LOGICAL_CSS: "right" is physical: write "insetInlineEnd" (a style because line 2 gives it to lib.useRows(...))',
  ]);
});

test("a file that does not parse fails the gate by its name and line, not with a stack, and is told where the scanner's syntax is listed", () => {
  const out = violations(fixtureRoot({ "packages/ui/src/components/A.tsx": "export const A = () => <div>;\n" }));
  assert.equal(out.length, 2);
  assert.match(out[0], /^packages\/ui\/src\/components\/A\.tsx:1: LOGICAL_CSS: does not parse: /);
  assert.equal(out[1], "LOGICAL_CSS: fix the syntax; if the repository now uses syntax the scanner does not read (a decorator, `import defer`), add its plugin to parseSource in scripts/i18n/source.mjs.");
});
