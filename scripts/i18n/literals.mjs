// check-i18n.mjs, the rules about text written in code: a literal where a person would read it
// (I18N_LITERAL) and a message built by joining pieces (I18N_JOINED). What is refused is a message
// for people, not a string: a position is read only when its value reaches a person.
//
// Read strictly (any letter or digit is a literal):
// - JSX text and the strings a JSX expression renders;
// - what is text by its name, as a JSX attribute, an object property or a parameter default
//   (`{ label: "File" }`, `{ closeLabel = "Close" }`): `title`, `alt`, `placeholder`, `label`,
//   `sublabel`, `tooltip`, `description`, a name ending in Label, Title, Text, Placeholder,
//   Description or Tooltip, and ARIA's text attributes;
// - text assigned to the page (`document.title = `, `x.textContent = `);
// - the desktop app's menu, dialog and notification calls: the text options of Electron's
//   `Menu.buildFromTemplate`, `new MenuItem`, `dialog.show*` and `new Notification`, and what is
//   given to `showErrorBox`, `setToolTip` and `setTitle`.
// Read as words (a capital and then small letters, or a space between two words): every other JSX
// attribute, since the design system takes its text through props of any name (`play="Play"`).
// Not read: `data-*`; class names; ARIA's states and references; `key`, `rel`, `style` and an
// SVG's geometry; the arguments of a call, so a key given to `t` is never a literal; and a
// product's own name standing alone (NAMES), which is written the same in every language.
import { calleeName, nameOf, unwrap, walk, yieldsMessage } from "./source.mjs";

const TEXT_ARIA = new Set(["aria-label", "aria-description", "aria-placeholder", "aria-roledescription", "aria-valuetext", "aria-braillelabel", "aria-brailleroledescription"]);
const TEXT_SUFFIX = /(Label|Title|Text|Placeholder|Description|Tooltip)$/;
const TEXT_NAME = new Set(["title", "alt", "placeholder", "label", "sublabel", "tooltip", "toolTip", "description", "textContent", "ariaLabel", "ariaDescription", "ariaPlaceholder", "ariaRoleDescription", "ariaValueText"]);
/** Attributes only the browser or React reads. */
const NOT_READ = new Set(["className", "class", "key", "rel", "style", "d", "viewBox", "points", "transform", "preserveAspectRatio"]);
/** Electron's calls that take text options, and the options that are text there and nowhere else. */
const DESKTOP_METHODS = new Set(["buildFromTemplate", "showMessageBox", "showMessageBoxSync", "showOpenDialog", "showOpenDialogSync", "showSaveDialog", "showSaveDialogSync", "showCertificateTrustDialog"]);
const DESKTOP_CLASSES = new Set(["MenuItem", "Notification"]);
const DESKTOP_TEXT = new Set(["message", "detail", "body", "subtitle", "buttons", "text", "name"]);
/** Calls whose own arguments are shown as they are. */
const SHOWN_ARGUMENTS = new Set(["showErrorBox", "setToolTip", "setTitle"]);

/**
 * Names of products, the same in every language: Finisher, and the agents and services whose marks
 * packages/ui/src/lib/brands.ts draws. Only the name alone passes: "Open Finisher" is a message.
 */
const NAMES = new Set(["Finisher", "Claude", "Codex", "OpenAI", "fal.ai", "OpenRouter"]);

const STRICT = /[\p{L}\p{N}]/u;
/** A capital and then small letters ("Play"), or a space between two words. A token in capitals (POST, UTC, H264) is a name for the program. */
const WORDS = /^\p{Lu}\p{Ll}|[\p{L}\p{N}]\s+[\p{L}\p{N}]/u;

const isTextName = (name) => TEXT_NAME.has(name) || TEXT_ARIA.has(name) || TEXT_SUFFIX.test(name);
const isDesktopCall = (node) => (node.type === "NewExpression" ? DESKTOP_CLASSES.has(calleeName(node)) : DESKTOP_METHODS.has(calleeName(node)));

/** How an attribute's literal is read: "strict", "words", or undefined when it is not read. */
function attributeMode(name) {
  if (name === undefined || name.startsWith("data-")) return undefined;
  if (isTextName(name)) return "strict";
  if (name.startsWith("aria-") || NOT_READ.has(name)) return undefined;
  return "words";
}

/** Whether `text`, written between a template's `parts`, is a literal under `mode`. */
function reads(mode, text, parts = [text]) {
  if (!parts.some((part) => STRICT.test(part)) || NAMES.has(text.trim())) return false;
  return mode === "strict" || WORDS.test(text.trim());
}

/**
 * The literals a value can be: itself, either branch of a condition, the sides of `+`, a list's
 * elements, a default. Never a call's arguments. Each is `{ node, text }`.
 */
function* literalsIn(value, mode) {
  const node = unwrap(value);
  if (node === null || node === undefined) return;
  if (node.type === "StringLiteral") {
    if (reads(mode, node.value)) yield { node, text: node.value };
  } else if (node.type === "TemplateLiteral") {
    const parts = node.quasis.map((q) => q.value.cooked ?? q.value.raw);
    if (reads(mode, parts.join(" x "), parts)) yield { node, text: parts.join("${…}") };
    for (const expression of node.expressions) yield* literalsIn(expression, mode);
  } else if (node.type === "ConditionalExpression") {
    yield* literalsIn(node.consequent, mode);
    yield* literalsIn(node.alternate, mode);
  } else if (node.type === "LogicalExpression" || (node.type === "BinaryExpression" && node.operator === "+")) {
    yield* literalsIn(node.left, mode);
    yield* literalsIn(node.right, mode);
  } else if (node.type === "ArrayExpression") {
    for (const element of node.elements) yield* literalsIn(element, mode);
  } else if (node.type === "SequenceExpression") {
    yield* literalsIn(node.expressions.at(-1), mode);
  } else if (node.type === "JSXExpressionContainer") {
    yield* literalsIn(node.expression, mode);
  } else if (node.type === "AssignmentPattern") {
    yield* literalsIn(node.right, mode);
  }
}

const shown = (text) => JSON.stringify(text.trim().replace(/\s+/g, " "));
const isElement = (node) => node?.type === "JSXElement" || node?.type === "JSXFragment";

/** The operands of a chain of `+`. */
function operands(node) {
  const at = unwrap(node);
  return at.type === "BinaryExpression" && at.operator === "+" ? [...operands(at.left), ...operands(at.right)] : [at];
}

/** Why the children of one element are a joined sentence, or undefined. */
function joinedChildren(element) {
  const messages = element.children.filter((child) => child.type === "JSXExpressionContainer" && yieldsMessage(child.expression));
  if (messages.length === 0) return undefined;
  if (messages.length > 1) return { node: messages[0], what: "messages side by side in one element" };
  return element.children.some((child) => child.type === "JSXText" && child.value.trim() !== "") ? { node: messages[0], what: "a message beside text in one element" } : undefined;
}

/** The findings of a file's tree, `{ at, line, rule, what }`. `literals: false` leaves out I18N_LITERAL (a package whose text is not shown). */
export function textFindings(ast, { literals = true } = {}) {
  const out = [];
  const seen = new Set();
  const literal = (value, mode, where) => {
    if (!literals) return;
    for (const { node, text } of literalsIn(value, mode)) {
      if (seen.has(node)) continue;
      seen.add(node);
      out.push({ at: node.start, line: node.loc.start.line, rule: "I18N_LITERAL", what: `${shown(text)} ${where}` });
    }
  };
  const joined = (node, what) => out.push({ at: node.start, line: node.loc.start.line, rule: "I18N_JOINED", what });

  walk(ast, (node, above) => {
    const parent = above.at(-1);
    switch (node.type) {
      case "JSXText": {
        if (!literals || !reads("strict", node.value)) break;
        const lead = node.value.slice(0, node.value.length - node.value.trimStart().length);
        out.push({ at: node.start + lead.length, line: node.loc.start.line + lead.split("\n").length - 1, rule: "I18N_LITERAL", what: `${shown(node.value)} in JSX text` });
        break;
      }
      case "JSXExpressionContainer":
        if (isElement(parent)) literal(node.expression, "strict", "in a JSX expression");
        break;
      case "JSXAttribute": {
        const name = nameOf(node.name);
        const mode = attributeMode(name);
        if (mode !== undefined) literal(node.value, mode, `in the attribute ${name}`);
        break;
      }
      case "ObjectProperty": {
        const name = nameOf(node.key, node.computed);
        if (name !== undefined && (isTextName(name) || (DESKTOP_TEXT.has(name) && above.some(isDesktopCall)))) literal(node.value, "strict", `in the property ${name}`);
        break;
      }
      case "AssignmentExpression": {
        const left = unwrap(node.left);
        const name = left.type === "MemberExpression" ? nameOf(left.property, left.computed) : undefined;
        if (name !== undefined && isTextName(name)) literal(node.right, "strict", `assigned to ${name}`);
        break;
      }
      case "CallExpression":
      case "OptionalCallExpression":
      case "NewExpression": {
        const name = calleeName(node);
        if (SHOWN_ARGUMENTS.has(name) || (node.type === "NewExpression" && name === "Notification")) for (const argument of node.arguments) literal(argument, "strict", `given to ${name}`);
        if (name === "join" && node.type !== "NewExpression") {
          const list = unwrap(unwrap(node.callee).object);
          if (list.type === "ArrayExpression" && list.elements.some(yieldsMessage)) joined(node, "messages joined as a list");
        }
        break;
      }
      case "BinaryExpression":
        // Once for a chain: at its outermost `+`.
        if (node.operator === "+" && !(parent?.type === "BinaryExpression" && parent.operator === "+") && operands(node).some(yieldsMessage)) joined(node, "a message joined with +");
        break;
      case "TemplateLiteral":
        // A template that is one message and nothing else joins nothing.
        if (node.expressions.some(yieldsMessage) && (node.expressions.length > 1 || node.quasis.some((q) => q.value.raw !== ""))) joined(node, "a message inside a template");
        break;
      case "JSXElement":
      case "JSXFragment": {
        const why = joinedChildren(node);
        if (why !== undefined) joined(why.node, why.what);
        break;
      }
    }
  });
  return out;
}
