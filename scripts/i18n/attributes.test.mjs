// check-i18n.mjs, how an attribute's literal is read, by the element it is written on. The table
// is the acceptance list of review 1 (ruling B): the attributes a lane writes that are not text,
// and the few that are. `refused` is what the gate does; where the review's "rightly" column
// differs, the row says why.
import { test } from "node:test";
import assert from "node:assert/strict";
import { violations } from "../check-i18n.mjs";
import { tree } from "./fixture.mjs";

const A = "apps/client/src/a.tsx";
const refused = (tag, attribute) => violations(tree({ [A]: `export const A = () => <${tag} ${attribute} />;\n` })).some((line) => line.startsWith(`${A}:1: I18N_LITERAL: `));

/** `[attribute, element, refused]`: a lower-case element is the browser's, any other a component. */
const ATTRIBUTES = [
  // The review's "passed rightly".
  ['className="Card flex gap-1"', "Card", false],
  ['type="button"', "button", false],
  ['role="tabpanel"', "div", false],
  ['variant="primary"', "Button", false],
  ['href="/docs/Install"', "Link", false],
  ['href="https://finisher.app/Docs"', "a", false],
  ['id="main"', "div", false],
  ['key="Home"', "Tab", false],
  ['data-testid="Save button"', "Button", false],
  ['name="firstName"', "input", false],
  ['fill="currentColor"', "path", false],
  ['stroke="url(#Grad)"', "path", false],
  ['strokeLinecap="round"', "path", false],
  ['keyTimes="0; 1"', "animate", false],
  ['x1="0" y1="10"', "line", false],
  ['sizes="(max-width: 600px) 480px, 800px"', "img", false],
  ['autoComplete="current-password"', "input", false],
  ['accept="image/png, image/jpeg"', "input", false],
  ['locale="en-US"', "DateField", false],
  ['lang="en"', "span", false],
  ['method="POST"', "form", false],
  ['align="start"', "Popover", false],
  ['size="sm"', "Button", false],
  ['xmlns="http://www.w3.org/2000/svg"', "svg", false],
  ['crossOrigin="anonymous"', "img", false],
  ['inputMode="numeric"', "input", false],
  ['pattern="[A-Za-z]+"', "input", false],
  ['content="width=device-width, initial-scale=1"', "meta", false],
  ['media="(min-width: 600px) and (max-width: 900px)"', "source", false],
  ['labelPosition="top"', "Field", false],
  ['easing="cubic-bezier(0.2, 0, 0, 1)"', "Motion", false],
  ['mask="url(#m)"', "rect", false],
  ['gridArea="1 / 2 / 3 / 4"', "Box", false],
  // The review's "refused wrongly": each passes now, but for the three marked.
  ['id="Main"', "div", false],
  ['htmlFor="Name"', "label", false],
  // Two words of letters in a component's prop: the way out is data-testid, which is not read.
  ['testId="Save button"', "Button", true],
  ['name="ArrowLeft"', "Icon", false],
  ['code="KeyK"', "Shortcut", false],
  ['shortcut="Mod+K"', "MenuItem", false],
  ['keys="Shift+Enter"', "Kbd", false],
  ['triggerKey="Enter"', "Combobox", false],
  ['strokeDasharray="4 2"', "path", false],
  ['values="0 0 1 1"', "animate", false],
  ['gradientTransform="rotate(45 10 10)"', "linearGradient", false],
  ['fontFamily="Archivo"', "Text", false],
  ['fontFamily="Archivo Narrow"', "text", false],
  // Two words of letters in a component's prop cannot be told from text: a font is a token of the design system.
  ['fontFamily="Archivo Narrow"', "Text", true],
  ['srcSet="a.png 1x, b.png 2x"', "img", false],
  ['sandbox="allow-scripts allow-same-origin"', "iframe", false],
  ['autoComplete="shipping street-address"', "input", false],
  ['dateTime="2026-12-05 10:00"', "time", false],
  ['timeZone="Europe/Berlin"', "DateField", false],
  ['codec="Opus"', "Badge", false],
  ['format="ProRes"', "Badge", false],
  ['as="Fragment"', "Box", false],
  ['slot="Header"', "Card", false],
  ['tw="Card wide"', "div", false],
  // As testId: classes go in className, which is not read.
  ['tw="Card wide"', "Box", true],
  ['transition="opacity 150ms ease"', "Motion", false],
  ['offset="0 8"', "Popover", false],
  ['font="12px Archivo"', "Canvas", false],
  ['showTitle="hover"', "Chart", false],
  ['alignText="center"', "Chart", false],
  ['wrapText="balance"', "Heading", false],
  // The review's "refused rightly". One token passes whatever its case: the accepted cost of the rule.
  ['side="Left"', "Popover", false],
  ['tone="Warning"', "Badge", false],
  ['value="Untitled"', "Field", false],
  ['defaultValue="Untitled project"', "Field", true],
  ['animation="fade in"', "Motion", true],
  ['name="Save"', "Button", false],
  ['emptyState="nothing here"', "List", true],
];

for (const [attribute, tag, expected] of ATTRIBUTES) {
  test(`${attribute} on <${tag}> ${expected ? "is refused" : "passes"}`, () => {
    assert.equal(refused(tag, attribute), expected);
  });
}
