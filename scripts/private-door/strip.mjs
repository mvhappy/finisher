// Comments out of TypeScript and JavaScript source, string-aware (fc §2.4 gate 3): every comment
// character becomes a space and every newline stays, so lines and columns are the file's own.
// Strings and template literals are kept (plugin ids are string literals); a `${…}` inside a
// template is code again. Regular-expression literals are not recognised: a `//` or `/*` inside
// one would start a comment, so the gate's own patterns are built with `RegExp` strings.

/** `text` with its comments blanked. */
export function stripComments(text) {
  let out = "";
  /** What encloses the cursor: "code" at the top, "tpl" for a template, "${" for code inside one. */
  const stack = ["code"];
  let i = 0;
  const blank = (c) => (c === "\n" ? "\n" : " ");
  while (i < text.length) {
    const c = text[i];
    const top = stack[stack.length - 1];
    if (top === "tpl") {
      if (c === "\\") {
        out += text.slice(i, i + 2);
        i += 2;
      } else if (c === "`") {
        stack.pop();
        out += c;
        i++;
      } else if (c === "$" && text[i + 1] === "{") {
        stack.push("${");
        out += "${";
        i += 2;
      } else {
        out += c;
        i++;
      }
      continue;
    }
    if (c === "/" && text[i + 1] === "/") {
      while (i < text.length && text[i] !== "\n") {
        out += " ";
        i++;
      }
    } else if (c === "/" && text[i + 1] === "*") {
      const end = text.indexOf("*/", i + 2);
      const stop = end === -1 ? text.length : end + 2;
      for (; i < stop; i++) out += blank(text[i]);
    } else if (c === '"' || c === "'") {
      let j = i + 1;
      while (j < text.length && text[j] !== c && text[j] !== "\n") j += text[j] === "\\" ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (c === "`") {
      stack.push("tpl");
      out += c;
      i++;
    } else if (top === "${" && c === "}") {
      stack.pop();
      out += c;
      i++;
    } else {
      if (top === "${" && c === "{") stack.push("{");
      else if (top === "{" && c === "}") stack.pop();
      else if (c === "{" && stack.length > 1) stack.push("{");
      out += c;
      i++;
    }
  }
  return out;
}

/**
 * Rust `text` with its comments blanked (line, block, nested block and doc comments). Strings,
 * raw strings (`r"…"`, `r#"…"#`, `b"…"`) and char literals are kept; a lifetime (`'a`) is not a
 * char literal.
 */
export function stripRustComments(text) {
  let out = "";
  let i = 0;
  const blank = (c) => (c === "\n" ? "\n" : " ");
  while (i < text.length) {
    const c = text[i];
    if (c === "/" && text[i + 1] === "/") {
      while (i < text.length && text[i] !== "\n") {
        out += " ";
        i++;
      }
    } else if (c === "/" && text[i + 1] === "*") {
      let depth = 0;
      do {
        if (text[i] === "/" && text[i + 1] === "*") {
          depth++;
          out += "  ";
          i += 2;
        } else if (text[i] === "*" && text[i + 1] === "/") {
          depth--;
          out += "  ";
          i += 2;
        } else {
          out += blank(text[i]);
          i++;
        }
      } while (depth > 0 && i < text.length);
    } else if ((c === "r" || (c === "b" && text[i + 1] === "r")) && /^b?r#*"/.test(text.slice(i, i + 40)) && !/[\w$]/.test(text[i - 1] ?? "")) {
      const m = /^b?r(#*)"/.exec(text.slice(i));
      const end = text.indexOf(`"${m[1]}`, i + m[0].length);
      const stop = end === -1 ? text.length : end + 1 + m[1].length;
      out += text.slice(i, stop);
      i = stop;
    } else if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (c === "'") {
      // A char literal (`'a'`, `'\n'`, `'\u{1F600}'`), else a lifetime or a label.
      const m = /^'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'/.exec(text.slice(i, i + 12));
      const len = m ? m[0].length : 1;
      out += text.slice(i, i + len);
      i += len;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}
