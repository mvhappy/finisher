import { test } from "node:test";
import assert from "node:assert/strict";
import { cssFindings, logicalUtility, sourceFindings, violations } from "./check-logical-css.mjs";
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
    "7: text-align: right -> text-align: end",
    "8: border-top-left-radius -> border-start-start-radius",
    "9: border-right-color -> border-inline-end-color",
    "13: mr-2 -> me-2",
  ]);
});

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
  assert.match(bad.out, /^packages\/ui\/src\/components\/Dialog\.tsx:2: LOGICAL_CSS: "left-1\/2" is physical: write "start-1\/2", or centre without a side \(below\)$/m);
  assert.match(bad.out, /^LOGICAL_CSS: .*right-to-left.*ltr: or rtl:.*inset-x-0 mx-auto/m);
  const good = runGate("./check-logical-css.mjs", ["--root", fixtureRoot(CLEAN)]);
  assert.deepEqual(good, { code: 0, out: "" });
});

test("a file that does not parse fails the gate by its name and line, not with a stack, and is told where the scanner's syntax is listed", () => {
  const out = violations(fixtureRoot({ "packages/ui/src/components/A.tsx": "export const A = () => <div>;\n" }));
  assert.equal(out.length, 2);
  assert.match(out[0], /^packages\/ui\/src\/components\/A\.tsx:1: LOGICAL_CSS: does not parse: /);
  assert.equal(out[1], "LOGICAL_CSS: fix the syntax; if the repository now uses syntax the scanner does not read (a decorator, `import defer`), add its plugin to parseSource in scripts/i18n/source.mjs.");
});
