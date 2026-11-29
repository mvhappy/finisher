// Server paths in errors (8A Task 9b review, L2). fin-registry's I/O errors, a corrupt
// `registry.json` and a registry that cannot be opened name absolute paths under the server
// data or the registry's folder. Only a person (`human` principal) is told where those are
// (owner decision, 2026-11-08): everyone else gets the code, fixed words and the details that
// name no location.
import { pathToFileURL } from "node:url";
import type { FinError } from "@finisher/contracts";
import { finError, finErrorRaw } from "../errors.ts";

/**
 * After a start, a space, a quote, a backtick or `(=:,[`: a `file:` URL, an absolute POSIX path of
 * two or more parts (any script: `/media/jürgen/Disk`), a drive path, a `\\?\` path or a UNC
 * path inside a text. A Windows path stops short of a `\` that escapes a quote (`\"` in JSON
 * text, #496), taking `\\` as a pair (a prefix's separator too: `"C:\\"`), so a path in
 * JSON-escaped text leaves the text JSON.
 */
const PATH_LIKE = /(?:^|[\s"'(=:,`[])(?:file:\/\/[^\s"']*|\/[\p{L}\p{N}\p{M}_.@~+-]+(?:\/[\p{L}\p{N}\p{M}_.@~+-]*)+|[A-Za-z]:(?:\\\\|\\(?!["'])|\/)(?:[^\s"'\\]|\\\\|\\(?!["']))*|(?:\\\\)+\?(?:\\\\|\\(?!["']))(?:[^\s"'\\]|\\\\|\\(?!["']))*|(?:\\\\)+[\p{L}\p{N}\p{M}_.$-]+(?:\\\\|\\(?!["']))(?:[^\s"'\\]|\\\\|\\(?!["']))*)/u;
/** Detail keys that hold locations whatever their value looks like. */
const PATH_KEYS = new Set(["path", "dir", "file", "archive", "registryPath", "folder"]);

export const hasPath = (text: string): boolean => PATH_LIKE.test(text);

const escapeRe = (t: string) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * `text` with each of `roots` (a folder: server data, the home) replaced by `<path>` with what
 * follows it up to a space or quote, in its native, `\\?\`, `/`-separated and `file:` URL
 * forms (case-folded on Windows), then `stripPaths`: a root with a space in it (macOS's
 * `Application Support`, a Windows user name) goes whole, which `stripPaths` alone cannot do.
 */
export function stripRoots(text: string, roots: readonly string[]): string {
  return stripPaths(rootStripper(roots)(text));
}

/** `stripRoots` without its `stripPaths`, compiled once for `roots` (one alternation, longest form first). */
export function rootStripper(roots: readonly string[]): (text: string) => string {
  const forms = new Set<string>();
  for (const r of roots) {
    if (r.length < 2) continue;
    const slash = r.replaceAll("\\", "/");
    // A UNC root's verbatim spelling is `\\?\UNC\srv\share`, a drive's `\\?\C:\…`.
    const verbatim = r.startsWith("\\\\") ? `\\\\?\\UNC\\${r.slice(2)}` : `\\\\?\\${r}`;
    // Each Windows spelling also as JSON spells it once and twice (a hook's context holds JSON in JSON, #496).
    const esc = (t: string) => t.replaceAll("\\", "\\\\");
    for (const w of [r, verbatim]) for (const f of [w, esc(w), esc(esc(w))]) forms.add(f);
    for (const f of [slash, `file://${slash.startsWith("/") ? "" : "/"}${slash}`, pathToFileURL(r).href]) forms.add(f);
  }
  if (forms.size === 0) return (t) => t;
  // What follows a root up to a space, a quote, a backtick or `]`, and short of an escaped quote (`\"` in JSON text; `\\` is a pair).
  const alt = [...forms].sort((a, b) => b.length - a.length).map(escapeRe).join("|");
  const re = new RegExp(`(?:${alt})(?:[^\\s"'\`\\]\\\\]|\\\\\\\\|\\\\(?!["']))*`, process.platform === "win32" ? "gi" : "g");
  return (t) => t.replace(re, "<path>");
}

// A path part's characters (any script); what may not stand right before a folder `rebase` takes, and
// after it alone: more of a name, or a space, `(` or `,` and a run with a separator (`Film old/a.mov`).
const PART = String.raw`\p{L}\p{N}\p{M}_.@~+\-`;
const BEFORE = `(?<![${PART}$/\\\\])`;
// The run stops at its first separator, so a match is linear (not a scan to the run's end and back).
const AFTER = `(?![${PART}]|[\\s(,][^\\s"'\`/\\\\]*[/\\\\])`;

/**
 * `t` with `dir` and the paths below it (either separator; `\` on Windows or for a Windows-shaped
 * `dir`, never one that escapes a quote: `\"` in JSON text) as `as`: `"."` makes them relative
 * (`dir/a` is `a`, `dir` itself `.`), another word stands for the folder (`../../a`).
 * Case-folded on Windows. Only at a boundary: not inside a longer path (`/Backup/Users/jane/Film`
 * for `/Users/jane/Film`), and `dir` alone not followed by more of a name (`Film old/a.mov`,
 * `Film (2024)\a`), which `stripPaths` takes instead.
 */
export function rebase(t: string, dir: string, as: string, platform: NodeJS.Platform = process.platform): string {
  let out = t;
  const win = platform === "win32" || /^(?:[A-Za-z]:[\\/]|\\\\)/.test(dir);
  const flags = platform === "win32" ? "giu" : "gu";
  for (const d of new Set([dir, dir.replaceAll("\\", "/")])) {
    if (d.length < 2) continue;
    const e = escapeRe(d.replace(/[\\/]$/, ""));
    if (e === "") continue;
    const sep = win ? `(/|\\\\(?!["']))` : "(/)";
    out = out
      .replace(new RegExp(`${BEFORE}${e}${sep}`, flags), (_m, s: string) => (as === "." ? "" : `${as}${s}`))
      .replace(new RegExp(`${BEFORE}${e}${AFTER}`, flags), () => as);
  }
  return out;
}

/**
 * `text` with each path run opened by a bracket, a brace, a quote or a backtick replaced by
 * `<path>` up to its closer on the line, spaces and all (`open(/x/My Project/a.mov)`, #531),
 * one level of brackets inside it too (`Trip (2024)`); an opener without its closer is left to
 * the whitespace rules. A JSON-escaped quote (`\\"`) closes only a run it opened, so JSON text
 * escaped once or twice stays JSON (residual: a string value that contains an opener and a path
 * with no closer inside it, `{"a":"see {/x","n":1}`, runs on to a later closer; and text escaped
 * three times). Linear: a bracket's run stops at the next opener of its kind. Over-removes: for
 * logs, not for what a plugin reads.
 */
export function stripDelimitedPaths(text: string): string {
  return text.replace(DELIMITED, (m) => (m.startsWith('\\"') ? '\\"<path>\\"' : `${m[0]}<path>${m.at(-1)}`));
}

// A `\\` that escapes a quote (`\\"` in JSON text) starts no path.
// A closer followed by more of a path (`[C:\\x]\\name`) ends no run: the patterns take it.
const GLUED = String.raw`(?![\\/\w])`;
const PATH_START = String.raw`(?:file:/|[A-Za-z]:[\\/]|\/|\\(?!["']))`;
const bracketed = (o: string, c: string): string => {
  const [eo, ec] = [escapeRe(o), escapeRe(c)];
  const plain = `[^${eo}${ec}\\n]`;
  return `${eo}${PATH_START}(?:${plain}|${eo}${plain}*${ec})*${ec}${GLUED}`;
};
// A lone `\\` is followed by neither the quote nor another `\\` (a run of them pairs one way only:
// linear), and the opening quote is not an escaped one (`\\"` is the JSON alternative's).
const quoted = (q: string): string => `(?<!\\\\)${q}${PATH_START}(?:[^${q}\\\\\\n]|\\\\\\\\|\\\\(?![${q}\\\\]))*${q}${GLUED}`;
const DELIMITED = new RegExp(
  [
    // JSON-escaped quotes first: `\"…\"`, whose run may hold `\\` pairs.
    // Inside it every `\\` of the text comes as a pair, the start's too.
    String.raw`\\"(?:file:/|[A-Za-z]:(?:\\\\|/)|/|\\\\)(?:[^"\\\n]|\\\\)*\\"${GLUED}`,
    bracketed("(", ")"),
    bracketed("<", ">"),
    bracketed("[", "]"),
    bracketed("{", "}"),
    quoted('"'),
    quoted("'"),
    quoted("`"),
  ].join("|"),
  "g",
);

/** `text` with every path-like run replaced by `<path>` (the separator before it is kept). */
export function stripPaths(text: string): string {
  return text.replace(new RegExp(PATH_LIKE.source, "gu"), (m) => {
    const lead = /^[\s"'(=:,`[]/.test(m) ? m[0] : "";
    return `${lead}<path>`;
  });
}

/**
 * What a plugin may not see (#439, `fin_core::plugin_paths`), stricter than `PATH_LIKE`: any run
 * that starts at a root (`/`, `\`, after a label's `:` too: `file:/x`, `asset:/x`), one part or
 * many, any script, or a drive (`C:x`, `C:\x`).
 */
const PLUGIN_PATH = /(^|[\s"'(<{=:,`[])(?:[/\\][^\s"',;)\]]+|[A-Za-z]:[^\s"',;)\]]+)/;

/**
 * `text` as a plugin's log or a reply to a plugin may hold it: every location is `<path>`.
 * Delimited runs first, then `roots` (`rootStripper`: the host's folders, whole), then the patterns.
 */
export function stripPluginPaths(text: string, roots: (t: string) => string = (t) => t): string {
  return stripPaths(roots(stripDelimitedPaths(text))).replace(new RegExp(PLUGIN_PATH.source, "g"), "$1<path>");
}

/**
 * The strictest form, for a command's `data` an agent sees (8J Task 3, spec fc §6.3 M2): a run
 * that starts at a root (`/`, `\`) or a drive (`C:x`, `C:\x`) after anything but more of a name
 * (`;`, `|`, `{`, `→`, an unseen character …), one part or many, and goes on across a space when
 * the next word holds a separator (`/srv/My Project/cut.mov` whole). A relative path (`a/b`,
 * `./a`, `~/a`) stays.
 */
// Across a space, a word that holds a separator is more of the path before it.
const MORE = String.raw`(?:[ \t][^\s"',;)\]\/\\]*[\/\\][^\s"',;)\]]*)`;
const DATA_PATH = new RegExp(String.raw`(?<![\p{L}\p{N}\p{M}_.@~+\-\/\\])(?:[\/\\]|[A-Za-z]:)[^\s"',;)\]]+${MORE}*`, "gu");
/** A `<path>` the earlier passes left (a root, `PATH_LIKE`) and the words of the path after it. */
const PATH_MORE = new RegExp(`<path>${MORE}+`, "gu");
/** A URL with a scheme of its own (`https://…`, never `file:`), kept as it is. */
const URL_RUN = /(?<![\p{L}\p{N}\p{M}_.@~+\-])(?!file:)[A-Za-z][A-Za-z0-9+.-]+:\/\/[^\s"'<>]*/giu;

/**
 * `text` as an agent may see a plugin's `data` (spec fc §6.3 M2): `stripPluginPaths`'s order
 * (delimited runs, `roots` whole, `PATH_LIKE`) and then `DATA_PATH` for what they leave, so every
 * location is `<path>`. A `scheme://` URL stays as it is; a root inside it still goes (`roots`).
 */
export function stripDataPaths(text: string, roots: (t: string) => string = (t) => t): string {
  const t = roots(stripDelimitedPaths(text));
  const strip = (s: string) => stripPaths(s).replace(DATA_PATH, "<path>").replace(PATH_MORE, "<path>");
  let out = "";
  let at = 0;
  for (const m of t.matchAll(URL_RUN)) {
    out += strip(t.slice(at, m.index)) + m[0];
    at = m.index + m[0].length;
  }
  return out + strip(t.slice(at));
}

function cleanValue(v: unknown, has: (t: string) => boolean = hasPath): unknown {
  if (typeof v === "string") return has(v) ? undefined : v;
  if (Array.isArray(v)) return v.map((x) => cleanValue(x, has)).filter((x) => x !== undefined);
  if (v !== null && typeof v === "object") {
    const out: Record<string, unknown> = {};
    const o = v as Record<string, unknown>;
    // A nested error keeps its shape (its catalogue row requires `message`): a message that
    // names a location gets the scrubbed words instead of being dropped.
    const nested = typeof o["code"] === "string" && typeof o["message"] === "string";
    for (const [k, x] of Object.entries(o)) {
      if (PATH_KEYS.has(k)) continue;
      if (nested && k === "message" && has(x as string)) {
        out[k] = scrubbedMessage(o["code"] as string);
        continue;
      }
      const c = cleanValue(x, has);
      if (c !== undefined) out[k] = c;
    }
    return out;
  }
  return v;
}

/** The words an error that named a location gets instead. */
export const scrubbedMessage = (code: string): string => `${code}: the server could not complete this; where it failed is shown only to the server's owner`;

/** `e` without server locations: its code stays. */
export function scrubParts(e: { readonly code: string; readonly message: string; readonly details?: unknown; readonly fix?: string | undefined }, has: (t: string) => boolean = hasPath): { code: string; message: string; details: unknown; fix?: string } {
  const details = cleanValue(e.details ?? {}, has) ?? {};
  const message = has(e.message) ? scrubbedMessage(e.code) : e.message;
  const fix = e.fix !== undefined && !has(e.fix) ? e.fix : undefined;
  return { code: e.code, message, details, ...(fix === undefined ? {} : { fix }) };
}

export function scrubError(e: FinError): FinError {
  const p = scrubParts(e);
  return finErrorRaw(p.code, p.message, p.details, p.fix);
}
