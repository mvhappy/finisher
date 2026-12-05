// check-i18n.mjs, the rule about a message built by joining pieces (I18N_JOINED). Word order
// differs between languages, so a sentence is one message with arguments, never a message put
// beside something else: with `+`, inside a template, in a list that is joined, or as neighbours
// in one JSX element.
import { calleeName, unwrap, walk, yieldsMessage } from "./source.mjs";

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
          const list = unwrap(unwrap(node.callee).object);
          if (list.type === "ArrayExpression" && list.elements.some(yieldsMessage)) joined(node, "messages joined as a list");
        }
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
