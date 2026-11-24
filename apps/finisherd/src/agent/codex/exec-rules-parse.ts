// A Codex exec-policy rules file read as a whitelist (Gitea #290, reviews of 2dac34d0d and
// f83666400): Finisher never executes Starlark, so it counts allows only in a file whose every
// statement it can read exactly, and any other file counts as at least one allow (fail closed).
//
// The accepted language, in one lazy pass (tokens made as the parse asks for them, so a file stops
// at its first token outside the language), with lists nested at most `LIST_DEPTH` deep:
// - statements: only `prefix_rule(...)` calls, one per line; blank lines, `#` comments, CRLF and
//   newlines inside the brackets are allowed;
// - arguments: positional ones first, in Codex 0.167.0's order (`execpolicy/src/parser.rs`:
//   `pattern, decision, match, not_match, justification, canonical_matching`), then keyword ones
//   of those names, each named at most once; a trailing comma;
// - values: a plain string literal (`"…"` or `'…'`: no prefix, no triple quotes, no newline, an
//   escape is kept as written) or a list of values, nested at most `LIST_DEPTH` deep;
//   `canonical_matching` takes only the literal `True` or `False`.
// Anything else (another name, a number, an operator, `if`, `lambda`, `def`, `load`, an alias, an
// f-string or other prefixed string, `;`, a line continuation, a lone CR, a BOM, deeper lists)
// makes the whole file unreadable: `countAllows` returns null.
//
// Each call is an allow unless its decision (keyword, or the second positional argument) is the
// literal `prompt` or `forbidden` as written; an omitted decision is Codex's allow, and a decision
// written with escapes reads as an allow too.

/** Lists nest at most this deep (`pattern = [["a", "b"], "c"]` is two). */
export const LIST_DEPTH = 3;
const PARAMS = ["pattern", "decision", "match", "not_match", "justification", "canonical_matching"] as const;
const SAFE = new Set(["prompt", "forbidden"]);
const BOOLS = new Set(["True", "False"]);

type Tok = { readonly k: "name" | "op" | "str"; readonly v: string } | { readonly k: "nl" | "eof" | "bad" };
const BAD: Tok = { k: "bad" };
const EOF: Tok = { k: "eof" };
const NL: Tok = { k: "nl" };

/** Tokens of `text`, made on demand; a character or string outside the language is `bad`. */
class Lexer {
  readonly #text: string;
  #i = 0;
  #depth = 0;
  readonly #ahead: Tok[] = [];

  constructor(text: string) {
    this.#text = text;
  }

  peek(n = 0): Tok {
    while (this.#ahead.length <= n) this.#ahead.push(this.#lex());
    return this.#ahead[n]!;
  }

  next(): Tok {
    const t = this.peek();
    this.#ahead.shift();
    return t;
  }

  #lex(): Tok {
    const text = this.#text;
    const n = text.length;
    for (;;) {
      if (this.#i >= n) return EOF;
      const c = text[this.#i]!;
      if (c === " " || c === "\t" || c === "\f" || (c === "\r" && text[this.#i + 1] === "\n")) {
        this.#i++;
      } else if (c === "\n") {
        this.#i++;
        if (this.#depth === 0) return NL;
      } else if (c === "#") {
        while (this.#i < n && text[this.#i] !== "\n") this.#i++;
      } else break;
    }
    const i = this.#i;
    const c = text[i]!;
    if (c === '"' || c === "'") {
      // No triple quotes: `""` followed by the same quote is refused, an empty string is not.
      if (text[i + 1] === c && text[i + 2] === c) return BAD;
      let j = i + 1;
      for (; j < n && text[j] !== c; j++) {
        if (text[j] === "\n" || text[j] === "\r") return BAD;
        if (text[j] === "\\") {
          j++;
          if (j >= n || text[j] === "\n" || text[j] === "\r") return BAD;
        }
      }
      if (j >= n) return BAD;
      this.#i = j + 1;
      return { k: "str", v: text.slice(i + 1, j) };
    }
    if ((c >= "a" && c <= "z") || (c >= "A" && c <= "Z") || c === "_") {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_]/.test(text[j]!)) j++;
      // A name touching a quote is a prefixed string (f"", r"", b""): refused.
      if (text[j] === '"' || text[j] === "'") return BAD;
      this.#i = j;
      return { k: "name", v: text.slice(i, j) };
    }
    if (c === "(" || c === "[") this.#depth++;
    else if (c === ")" || c === "]") {
      if (--this.#depth < 0) return BAD;
    } else if (c !== "," && c !== "=") return BAD;
    this.#i = i + 1;
    return { k: "op", v: c };
  }
}

const isOp = (t: Tok, v: string) => t.k === "op" && t.v === v;

/** The allow rules of one file's text; null: not in the accepted language (count it as an allow). */
export function countAllows(text: string): number | null {
  const lx = new Lexer(text);
  /** A string or a list of strings from the lexer: the string, null for a list, false for neither. */
  const value = (depth: number): string | null | false => {
    const t = lx.next();
    if (t.k === "str") return t.v;
    if (!isOp(t, "[") || depth >= LIST_DEPTH) return false;
    while (!isOp(lx.peek(), "]")) {
      if (value(depth + 1) === false) return false;
      if (isOp(lx.peek(), ",")) lx.next();
      else if (!isOp(lx.peek(), "]")) return false;
    }
    lx.next();
    return null;
  };
  let count = 0;
  for (;;) {
    const t = lx.next();
    if (t.k === "eof") return count;
    if (t.k === "nl") continue;
    if (t.k !== "name" || t.v !== "prefix_rule" || !isOp(lx.next(), "(")) return null;
    const seen = new Set<string>();
    let positional = 0;
    let keyword = false;
    let decision: string | null | undefined;
    while (!isOp(lx.peek(), ")")) {
      const cur = lx.peek();
      let param: string;
      if (cur.k === "name" && isOp(lx.peek(1), "=")) {
        param = cur.v;
        if (!(PARAMS as readonly string[]).includes(param)) return null;
        keyword = true;
        lx.next();
        lx.next();
      } else {
        if (keyword || positional >= PARAMS.length) return null;
        param = PARAMS[positional++]!;
      }
      if (seen.has(param)) return null;
      seen.add(param);
      if (param === "canonical_matching") {
        const b = lx.next();
        if (b.k !== "name" || !BOOLS.has(b.v)) return null;
      } else {
        const v = value(0);
        if (v === false) return null;
        if (param === "decision") decision = v;
      }
      if (isOp(lx.peek(), ",")) lx.next();
      else if (!isOp(lx.peek(), ")")) return null;
    }
    lx.next();
    // One statement per line.
    const end = lx.peek();
    if (end.k !== "nl" && end.k !== "eof") return null;
    if (decision === undefined || decision === null || !SAFE.has(decision)) count++;
  }
}
