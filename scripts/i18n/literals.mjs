// check-i18n.mjs, the rule about text written in code: a literal where a person would read it
// (I18N_LITERAL). What is refused is a message for people, not a string: a position is read only
// when its value reaches a person.
//
// Read as it is shown (any letter or digit is a literal):
// - JSX text and the strings a JSX expression renders;
// - what is text by its name (i18n/names.mjs) as an object property or a parameter default
//   (`{ label: "File" }`, `{ closeLabel = "Close" }`), and text assigned to the page
//   (`document.title = `, `x.textContent = `);
// - the desktop app's menu, dialog and notification calls: the text options of Electron's
//   `Menu.buildFromTemplate`, `new MenuItem`, `dialog.show*` and `new Notification`, and what is
//   given to `showErrorBox`, `setToolTip` and `setTitle`;
// - what the browser's own `alert`, `confirm` and `prompt` are given, and what `setAttribute`
//   gives an attribute that is text.
// Read by its name and its element: a JSX attribute (the three tiers of i18n/names.mjs).
// Not read: the arguments of a call, so a key given to `t` is never a literal; and a product's
// own name standing alone, which is written the same in every language.
import { attributeMode, isDomText, isIntrinsic, nameMode, reads } from "./names.mjs";
import { calleeName, nameOf, textOf, unwrap, walk } from "./source.mjs";

/** Electron's calls that take text options, and the options that are text there and nowhere else. */
const DESKTOP_METHODS = new Set(["buildFromTemplate", "showMessageBox", "showMessageBoxSync", "showOpenDialog", "showOpenDialogSync", "showSaveDialog", "showSaveDialogSync", "showCertificateTrustDialog"]);
const DESKTOP_CLASSES = new Set(["MenuItem", "Notification"]);
const DESKTOP_TEXT = new Set(["message", "detail", "body", "subtitle", "buttons", "text", "name"]);
/** Calls whose own arguments are shown as they are. */
const SHOWN_ARGUMENTS = new Set(["showErrorBox", "setToolTip", "setTitle"]);
/** The browser's own dialogs: shown as given when called bare or on the window, not as a method of anything else. */
const BROWSER_DIALOGS = new Set(["alert", "confirm", "prompt"]);
const WINDOW = new Set(["window", "globalThis", "self"]);

/** Whether a call is to the browser's own `alert`, `confirm` or `prompt`. */
function isBrowserDialog(node) {
  const callee = unwrap(node.callee);
  if (callee.type === "Identifier") return true;
  const object = unwrap(callee.object);
  return object?.type === "Identifier" && WINDOW.has(object.name);
}

const isDesktopCall = (node) => (node.type === "NewExpression" ? DESKTOP_CLASSES.has(calleeName(node)) : DESKTOP_METHODS.has(calleeName(node)));

/**
 * The literals a value can be: itself, either branch of a condition, the sides of `+`, a list's
 * elements, a default. Never a call's arguments. Each is `{ node, text }`. `alone`: the value is
 * the whole of its position, not a piece of a sum or one of several children.
 */
function* literalsIn(value, mode, alone = true) {
  const node = unwrap(value);
  if (node === null || node === undefined) return;
  if (node.type === "StringLiteral") {
    if (reads(mode, node.value, [node.value], alone)) yield { node, text: node.value };
  } else if (node.type === "TemplateLiteral") {
    const parts = node.quasis.map((q) => q.value.cooked ?? q.value.raw);
    if (reads(mode, parts.join("${…}"), parts, alone)) yield { node, text: parts.join("${…}") };
    for (const expression of node.expressions) yield* literalsIn(expression, mode, false);
  } else if (node.type === "ConditionalExpression") {
    yield* literalsIn(node.consequent, mode, alone);
    yield* literalsIn(node.alternate, mode, alone);
  } else if (node.type === "LogicalExpression") {
    yield* literalsIn(node.left, mode, alone);
    yield* literalsIn(node.right, mode, alone);
  } else if (node.type === "BinaryExpression" && node.operator === "+") {
    yield* literalsIn(node.left, mode, false);
    yield* literalsIn(node.right, mode, false);
  } else if (node.type === "ArrayExpression") {
    for (const element of node.elements) yield* literalsIn(element, mode, alone);
  } else if (node.type === "SequenceExpression") {
    yield* literalsIn(node.expressions.at(-1), mode, alone);
  } else if (node.type === "JSXExpressionContainer") {
    yield* literalsIn(node.expression, mode, alone);
  } else if (node.type === "AssignmentPattern") {
    yield* literalsIn(node.right, mode, alone);
  }
}

const shown = (text) => JSON.stringify(text.trim().replace(/\s+/g, " "));
const isElement = (node) => node?.type === "JSXElement" || node?.type === "JSXFragment";
/** Whether `child` is all its element says: beside it are only elements and what shows nothing. */
const isOnlyText = (element, child) =>
  element.children.every((c) => c === child || isElement(c) || (c.type === "JSXText" && c.value.trim() === "") || (c.type === "JSXExpressionContainer" && c.expression.type === "JSXEmptyExpression"));

/** Whether the node under `above` is written in a component's prop, and not in a function there (a handler's payload is not the prop's). */
function inComponentProp(above) {
  for (let i = above.length - 1; i > 0; i--) {
    const node = above[i];
    if (node.type === "ArrowFunctionExpression" || node.type === "FunctionExpression") return false;
    if (node.type === "JSXAttribute") return !isIntrinsic(above[i - 1].name);
  }
  return false;
}

/** The literals of a file's tree, `{ at, line, rule, what }`. */
export function literalFindings(ast) {
  const out = [];
  const seen = new Set();
  const literal = (value, mode, where, alone = true) => {
    for (const { node, text } of literalsIn(value, mode, alone)) {
      if (seen.has(node)) continue;
      seen.add(node);
      out.push({ at: node.start, line: node.loc.start.line, rule: "I18N_LITERAL", what: `${shown(text)} ${where}` });
    }
  };

  walk(ast, (node, above) => {
    const parent = above.at(-1);
    switch (node.type) {
      case "JSXText": {
        if (!reads("text", node.value, [node.value], isOnlyText(parent, node))) break;
        const lead = node.value.slice(0, node.value.length - node.value.trimStart().length);
        out.push({ at: node.start + lead.length, line: node.loc.start.line + lead.split("\n").length - 1, rule: "I18N_LITERAL", what: `${shown(node.value)} in JSX text` });
        break;
      }
      case "JSXExpressionContainer":
        if (isElement(parent)) literal(node.expression, "text", "in a JSX expression", isOnlyText(parent, node));
        break;
      case "JSXAttribute": {
        const name = nameOf(node.name);
        const mode = attributeMode(name, isIntrinsic(parent.name));
        if (mode !== undefined) literal(node.value, mode, `in the attribute ${name}`);
        break;
      }
      case "ObjectProperty": {
        const name = nameOf(node.key, node.computed);
        if (name === undefined) break;
        // In a desktop call every text name is shown as written: a button's label has no options.
        const desktop = (DESKTOP_TEXT.has(name) || nameMode(name) !== undefined) && above.some(isDesktopCall);
        const mode = desktop ? "text" : nameMode(name, inComponentProp(above));
        if (mode !== undefined) literal(node.value, mode, `in the property ${name}`);
        break;
      }
      case "AssignmentExpression": {
        const left = unwrap(node.left);
        const name = left.type === "MemberExpression" ? nameOf(left.property, left.computed) : undefined;
        const mode = name === undefined ? undefined : nameMode(name);
        if (mode !== undefined) literal(node.right, mode, `assigned to ${name}`);
        break;
      }
      case "CallExpression":
      case "OptionalCallExpression":
      case "NewExpression": {
        const name = calleeName(node);
        const isNew = node.type === "NewExpression";
        if (SHOWN_ARGUMENTS.has(name) || (isNew && name === "Notification") || (!isNew && BROWSER_DIALOGS.has(name) && isBrowserDialog(node))) {
          for (const argument of node.arguments) literal(argument, "text", `given to ${name}`);
        } else if (name === "setAttribute" && !isNew && isDomText(textOf(unwrap(node.arguments[0])))) literal(node.arguments[1], "text", "given to setAttribute");
        break;
      }
    }
  });
  return out;
}
