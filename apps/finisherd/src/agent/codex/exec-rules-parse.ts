// A Codex exec-policy rules file read as a whitelist (Gitea #290, review of 2dac34d0d): Finisher
// never executes Starlark, so it counts allows only in a file whose every statement it can read
// exactly, and any other file counts as at least one allow (fail closed).
//
// The accepted language, in one linear pass (tokens, then a descent bounded by `LIST_DEPTH`):
// - statements: only `prefix_rule(...)` calls, one per line; blank lines, `#` comments, CRLF and
//   newlines inside the brackets are allowed;
// - arguments: positional ones first, in the order `pattern, decision, justification, match,
//   not_match`, then keyword ones of those names, each named at most once; a trailing comma;
// - values: a plain string literal (`"…"` or `'…'`: no prefix, no triple quotes, no newline, an
//   escape is kept as written) or a list of values, nested at most `LIST_DEPTH` deep.
// Anything else (another name, a number, an operator, `if`, `lambda`, `def`, `load`, an alias, an
// f-string or other prefixed string, `;`, a line continuation, deeper lists) makes the whole file
// unreadable: `countAllows` returns null.
//
// Each call is an allow unless its decision (keyword, or the second positional argument) is the
// literal `prompt` or `forbidden` as written; an omitted decision is Codex's allow, and a decision
// written with escapes reads as an allow too.

/** Lists nest at most this deep (`pattern = [["a", "b"], "c"]` is two). */
export const LIST_DEPTH = 3;
const PARAMS = ["pattern", "decision", "justification", "match", "not_match"] as const;
const SAFE = new Set(["prompt", "forbidden"]);

type Tok = { readonly k: "name" | "op"; readonly v: string } | { readonly k: "str"; readonly v: string } | { readonly k: "nl" };

/** The tokens of `text`, or null for a character or string outside the accepted language. */
function tokens(text: string): Tok[] | null {
  const out: Tok[] = [];
  let depth = 0;
  let i = 0;
  const n = text.length;
  while (i < n) {
    const c = text[i]!;
    if (c === " " || c === "\t" || c === "\r" || c === "\f") {
      i++;
    } else if (c === "\n") {
      if (depth === 0) out.push({ k: "nl" });
      i++;
    } else if (c === "#") {
      while (i < n && text[i] !== "\n") i++;
    } else if (c === '"' || c === "'") {
      // No triple quotes: `""` followed by the same quote is refused, an empty string is not.
      if (text[i + 1] === c && text[i + 2] === c) return null;
      let j = i + 1;
      for (; j < n && text[j] !== c; j++) {
        if (text[j] === "\n" || text[j] === "\r") return null;
        if (text[j] === "\\") {
          j++;
          if (j >= n || text[j] === "\n" || text[j] === "\r") return null;
        }
      }
      if (j >= n) return null;
      out.push({ k: "str", v: text.slice(i + 1, j) });
      i = j + 1;
    } else if ((c >= "a" && c <= "z") || (c >= "A" && c <= "Z") || c === "_") {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_]/.test(text[j]!)) j++;
      // A name touching a quote is a prefixed string (f"", r"", b""): refused.
      if (text[j] === '"' || text[j] === "'") return null;
      out.push({ k: "name", v: text.slice(i, j) });
      i = j;
    } else if (c === "(" || c === "[") {
      depth++;
      out.push({ k: "op", v: c });
      i++;
    } else if (c === ")" || c === "]") {
      if (--depth < 0) return null;
      out.push({ k: "op", v: c });
      i++;
    } else if (c === "," || c === "=") {
      out.push({ k: "op", v: c });
      i++;
    } else return null;
  }
  return depth === 0 ? out : null;
}

/** The allow rules of one file's text; null: not in the accepted language (count it as an allow). */
export function countAllows(text: string): number | null {
  const t = tokens(text);
  if (t === null) return null;
  let p = 0;
  const op = (v: string) => t[p]?.k === "op" && (t[p] as { v: string }).v === v;
  /** A value from `p`: a string, or a list of values; false when it is neither. */
  const value = (depth: number): { str: string | null } | false => {
    const tok = t[p];
    if (tok?.k === "str") {
      p++;
      return { str: tok.v };
    }
    if (!op("[") || depth >= LIST_DEPTH) return false;
    p++;
    while (!op("]")) {
      if (value(depth + 1) === false) return false;
      if (op(",")) p++;
      else if (!op("]")) return false;
    }
    p++;
    return { str: null };
  };
  let count = 0;
  while (p < t.length) {
    const tok = t[p]!;
    if (tok.k === "nl") {
      p++;
      continue;
    }
    if (tok.k !== "name" || tok.v !== "prefix_rule") return null;
    p++;
    if (!op("(")) return null;
    p++;
    const seen = new Set<string>();
    let positional = 0;
    let keyword = false;
    let decision: string | null | undefined;
    while (!op(")")) {
      const cur = t[p];
      let param: string;
      if (cur?.k === "name" && t[p + 1]?.k === "op" && (t[p + 1] as { v: string }).v === "=") {
        param = cur.v;
        if (!(PARAMS as readonly string[]).includes(param)) return null;
        keyword = true;
        p += 2;
      } else {
        if (keyword || positional >= PARAMS.length) return null;
        param = PARAMS[positional++]!;
      }
      if (seen.has(param)) return null;
      seen.add(param);
      const v = value(0);
      if (v === false) return null;
      if (param === "decision") decision = v.str;
      if (op(",")) p++;
      else if (!op(")")) return null;
    }
    p++;
    // One statement per line.
    if (p < t.length && t[p]!.k !== "nl") return null;
    if (decision === undefined || decision === null || !SAFE.has(decision)) count++;
  }
  return count;
}
