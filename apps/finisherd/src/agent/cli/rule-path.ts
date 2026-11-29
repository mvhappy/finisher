// A Claude Code permission rule's path (`cli/frames.ts`, `claude/read-deny.ts`): `//` and the
// absolute path, the form the CLI matches; on Windows `//c/…` (its normalisation: drive letter in
// lower case, forward slashes). `(`, `)` and `[` are written as one-character classes (`[(]` is
// the CLI's own hint for a parenthesis); `*` and `?` stay bare, since its glob translator reads
// them as wildcards even inside a class: they over-match, which a deny may (checked against the
// translator and matcher of the 2.1.332 binary). A path the rules cannot spell (relative,
// `.`/`..`, a control character, a POSIX backslash, a Windows UNC path, whose matching form is not
// known) is answered with why, and the caller refuses: fail closed.
import { posix } from "node:path";

/** `(`, `)` and `[` as literals; `*` and `?` stay wildcards (module docs). */
const literal = (s: string): string => s.replace(/[()[]/g, (c) => `[${c}]`);

/** `dir` (absolute) as a rule's path (module docs), or why it cannot be spelt. */
export function rulePathOf(dir: string, os: NodeJS.Platform): { readonly path: string } | { readonly why: string } {
  if (/\p{Cc}/u.test(dir)) return { why: "a control character in its path" };
  let segs: string[];
  if (os === "win32") {
    if (/^[\\/]{2}/.test(dir)) return { why: "a network (UNC) path" };
    const m = /^([A-Za-z]):[\\/](.*)$/.exec(dir);
    if (m === null) return { why: "not an absolute path" };
    segs = [m[1]!.toLowerCase(), ...m[2]!.split(/[\\/]+/)];
  } else {
    if (!posix.isAbsolute(dir)) return { why: "not an absolute path" };
    if (dir.includes("\\")) return { why: "a backslash in its path" };
    segs = dir.split("/");
  }
  segs = segs.filter((s) => s !== "");
  if (segs.some((s) => s === "." || s === "..")) return { why: "a . or .. in its path" };
  return { path: `//${segs.map(literal).join("/")}` };
}
