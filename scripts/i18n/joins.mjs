// check-i18n.mjs, the rule about a message built by joining pieces (I18N_JOINED). Word order
// differs between languages, so a sentence is one message with arguments, never a message put
// beside something else: with `+` or `concat`, inside a template, in a list that is joined, or as
// neighbours in one JSX element. Not followed: a message through a variable (`a += x` after
// `a = t(...)`) or through a function (`String(t(...)) + x`), which need data flow.
import { calleeName, textOf, unwrap, walk, yieldsMessage } from "./source.mjs";

/** The operands of a chain of `+`. */
function operands(node) {
  const at = unwrap(node);
  return at.type === "BinaryExpression" && at.operator === "+" ? [...operands(at.left), ...operands(at.right)] : [at];
}

/** What a chain of calls is made on: the list under `[a, b].filter(Boolean).map(f)`. */
function listUnder(node) {
  let at = unwrap(node);
  while (at?.type === "CallExpression" || at?.type === "OptionalCallExpression") at = unwrap(unwrap(at.callee).object);
  return at;
}

/** Whether `node` can only be an element or nothing: `<Icon />`, `busy && <Spinner />`, `open ? <A /> : null`. */
function yieldsNode(node) {
  const at = unwrap(node);
  if (at === null || at === undefined) return false;
  if (at.type === "JSXElement" || at.type === "JSXFragment" || at.type === "NullLiteral" || at.type === "BooleanLiteral") return true;
  if (at.type === "Identifier") return at.name === "undefined";
  if (at.type === "ConditionalExpression") return yieldsNode(at.consequent) && yieldsNode(at.alternate);
  if (at.type === "LogicalExpression") return at.operator === "&&" ? yieldsNode(at.right) : yieldsNode(at.left) && yieldsNode(at.right);
  return false;
}

/** What a child of an element is to the message beside it: "space" (nothing is shown), "text", "value", or "node". */
function kindOf(child) {
  if (child.type === "JSXText") return child.value.trim() === "" ? "space" : "text";
  if (child.type !== "JSXExpressionContainer") return "node";
  if (child.expression.type === "JSXEmptyExpression") return "space";
  const written = textOf(unwrap(child.expression));
  if (written !== undefined) return written.trim() === "" ? "space" : "text";
  return yieldsNode(child.expression) ? "node" : "value";
}

/** Why the children of one element are a joined sentence, or undefined. */
function joinedChildren(element) {
  const { children } = element;
  const messages = children.filter((child) => child.type === "JSXExpressionContainer" && yieldsMessage(child.expression));
  if (messages.length === 0) return undefined;
  if (messages.length > 1) return { node: messages[0], what: "messages side by side in one element" };
  const [message] = messages;
  if (children.some((child) => child.type === "JSXText" && child.value.trim() !== "")) return { node: message, what: "a message beside text in one element" };
  // Its neighbour on each side, past what shows nothing. An element there is laid out, not read on.
  const at = children.indexOf(message);
  for (const step of [-1, 1]) {
    let i = at + step;
    while (children[i] !== undefined && kindOf(children[i]) === "space") i += step;
    const kind = children[i] === undefined ? "node" : kindOf(children[i]);
    if (kind !== "node") return { node: message, what: `a message beside ${kind === "text" ? "text" : "a value"} in one element` };
  }
  return undefined;
}

/** The joined messages of a file's tree, `{ at, line, rule, what }`. */
export function joinFindings(ast) {
  const out = [];
  const joined = (node, what) => out.push({ at: node.start, line: node.loc.start.line, rule: "I18N_JOINED", what });

  walk(ast, (node, above) => {
    const parent = above.at(-1);
    switch (node.type) {
      case "CallExpression":
      case "OptionalCallExpression":
        if (calleeName(node) === "join") {
          const list = listUnder(unwrap(node.callee).object);
          if (list?.type === "ArrayExpression" && list.elements.some(yieldsMessage)) joined(node, "messages joined as a list");
        } else if (calleeName(node) === "concat" && (yieldsMessage(unwrap(node.callee).object) || node.arguments.some(yieldsMessage))) joined(node, "a message joined with concat");
        break;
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
