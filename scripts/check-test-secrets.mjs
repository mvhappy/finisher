// Test servers keep their secrets in files (5B Decision 4; 6F Task 25, media spec §31.1). A
// finisherd in `FIN_SECRETS=auto` stores its data key and identity in the OS keychain (Windows'
// Credential Manager, the macOS Keychain, the Secret Service) under the service `finisher`, and
// nothing removes them with a run's folders: on a Windows host hundreds of test servers filled the
// user's store until no entry could be added.
//
// So, in test tooling (not the server, not the vitest files, which their configs pin):
// - every launch of finisherd (a `spawn`/`execFile`/`Command::new` of its `main.ts`, a command from
//   `serverCommand`, or `serve` imported in process) needs its own pin: an env object whose
//   `FIN_SECRETS: "file"` no later spread can override, a `process.env.FIN_SECRETS = "file"`
//   statement, or a Rust `.env("FIN_SECRETS", "file")` with no `.envs`/`.env_clear` after it in the
//   chain. An `env` is followed through `const` definitions, a pinning constant spread last, and
//   functions of the file that return a pinned env;
// - a call of a launcher helper (`HELPERS`) is a launch: pinned by the helper, or else by the
//   caller; a file of the test folders that the checked files import and that starts finisherd
//   must be a listed helper, so a new helper cannot hide a launch;
// - entry scripts only ever started by a pinned launcher are `STARTED_BY` it;
// - every vitest config pins `FIN_SECRETS=file` in its `env`.
// Each finding is `TEST_SECRETS <path>: <what>`.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

/** Entry scripts started only by another launcher, which pins `FIN_SECRETS` for them. */
export const STARTED_BY = {
  "scripts/e2e/plugin-code-server.mjs": "scripts/e2e/lib.mjs",
  "scripts/e2e/subagents-server.mjs": "scripts/e2e/lib.mjs",
};

/** The functions that start finisherd for their callers. */
export const HELPERS = [
  { file: "scripts/e2e/lib.mjs", name: "startServer" },
  { file: "packages/preview/harness/run-env.ts", name: "serverLaunch" },
  { file: "apps/finisherd/test/support/ndjson-client.ts", name: "startServer" },
];

const TEST_DIR = /(?:^|\/)(?:apps|packages)\/[^/]+\/test\//;
const VITEST_CONFIG = /(?:^|\/)[^/]*vitest\.config\.(?:ts|mts|mjs|js)$/;

/** Whether `path` (repo-relative, "/") is test tooling to check: not the server itself, not a vitest file (its config pins it), not docs. */
export function checked(path) {
  if (!/\.(?:mjs|cjs|js|ts|rs)$/.test(path) || VITEST_CONFIG.test(path)) return false;
  if (path.startsWith("apps/finisherd/src/") || path.startsWith("docs/")) return false;
  if (/\.test\.(?:mjs|cjs|js|ts)$/.test(path) || TEST_DIR.test(path)) return false;
  return path !== "scripts/check-test-secrets.mjs";
}

/** `text` without `//` and `/* … *\/` comments (a `//` inside a string literal is kept). */
function uncommented(text) {
  return text.replace(/\/\*[\s\S]*?\*\/|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)|\/\/[^\n]*/g, (m, str) => str ?? "");
}

const OPEN = { "(": ")", "[": "]", "{": "}" };

/** The index of the bracket closing the one at `at` (strings skipped), or `t.length`. */
function closing(t, at) {
  const stack = [];
  for (let i = at; i < t.length; i++) {
    const c = t[i];
    if (c === '"' || c === "'" || c === "`") {
      for (i++; i < t.length && t[i] !== c; i++) if (t[i] === "\\") i++;
    } else if (OPEN[c]) stack.push(OPEN[c]);
    else if (c === stack.at(-1)) {
      stack.pop();
      if (stack.length === 0) return i;
    }
  }
  return t.length;
}

/** The index of the `{` opening the body of the function whose `(` is at `paren` (a TypeScript return type, even an object type, skipped). */
function bodyStart(t, paren) {
  let i = closing(t, paren) + 1;
  while (/\s/.test(t[i] ?? "")) i++;
  if (t[i] === ":") {
    for (i++; i < t.length; i++) {
      if (t[i] === "{") {
        let j = i - 1;
        while (/\s/.test(t[j] ?? "")) j--;
        if (/[:|&,<(]/.test(t[j] ?? "")) {
          i = closing(t, i);
          continue;
        }
        return i;
      }
      if (OPEN[t[i]]) i = closing(t, i);
    }
  }
  return t.indexOf("{", i);
}

/** The text from `from` to the first top-level `stop` character (brackets and strings skipped). */
function until(t, from, stop) {
  for (let i = from; i < t.length; i++) {
    const c = t[i];
    if (c === '"' || c === "'" || c === "`") {
      for (i++; i < t.length && t[i] !== c; i++) if (t[i] === "\\") i++;
    } else if (OPEN[c]) i = closing(t, i);
    else if (stop.includes(c)) return t.slice(from, i);
  }
  return t.slice(from);
}

/** The pins in `text` that nothing after them can override (see the header). */
export function pinSites(text) {
  const t = uncommented(text);
  const out = [];
  for (const m of t.matchAll(/FIN_SECRETS["']?\s*:\s*["']file["']/g)) {
    const rest = until(t, m.index + m[0].length, "}");
    if (!/\.\.\./.test(until(rest, 0, "}"))) out.push(m.index);
  }
  for (const m of t.matchAll(/process\.env\.FIN_SECRETS\s*=(?!=)\s*["']file["']/g)) out.push(m.index);
  for (const m of t.matchAll(/\.env\(\s*"FIN_SECRETS"\s*,\s*"file"\s*\)/g)) {
    const chain = until(t, m.index + m[0].length, ";");
    const end = chain.search(/\.(?:spawn|output|status)\s*\(/);
    if (!/\.envs\s*\(|\.env_clear\s*\(|\.env\(\s*"FIN_SECRETS"/.test(end === -1 ? chain : chain.slice(0, end))) out.push(m.index);
  }
  return out.sort((a, b) => a - b);
}

const ENTRY = /finisherd["'/\\, ]+src["'/\\, ]+main\.ts(?!:\d)|["']src["']\s*,\s*["']main\.ts["']/;

/** The launches of finisherd in `text`: `{kind, args}` (`args`: the call's text). */
export function launchSites(text) {
  const t = uncommented(text);
  // Each name's bindings in order: whether a binding makes it finisherd's entry (a path to its
  // `main.ts`, or the command `serverCommand` answers); a parameter or other binding does not.
  const bindings = [];
  for (const m of t.matchAll(/(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=;]+)?=\s*([^;\n]*)/g)) bindings.push({ at: m.index, name: m[1], entry: ENTRY.test(m[2]) });
  for (const m of t.matchAll(/(?:const|let|var)\s*\[\s*([A-Za-z_$][\w$]*)[^\]]*\]\s*=\s*([^;\n]*)/g)) bindings.push({ at: m.index, name: m[1], entry: /\bserverCommand\s*\(/.test(m[2]) });
  for (const m of t.matchAll(/(?:function\s*[\w$]*\s*|=>?\s*)?\(([^()]*)\)\s*(?::[^{=]+)?(?:=>|\{)/g)) for (const n of m[1].split(",")) {
    const name = /^\s*\.{0,3}([A-Za-z_$][\w$]*)/.exec(n)?.[1];
    if (name !== undefined) bindings.push({ at: m.index, name, entry: false });
  }
  const isEntry = (name, at) => bindings.filter((b) => b.name === name && b.at < at).sort((a, b) => b.at - a.at)[0]?.entry === true;
  const out = [];
  for (const m of t.matchAll(/\b(?:spawn|spawnSync|execFile|execFileSync|fork)\s*\(/g)) {
    const open = m.index + m[0].length - 1;
    const args = t.slice(open + 1, closing(t, open));
    const first = until(args, 0, ",").trim();
    // The program (`cmd` from `serverCommand`) or the first element of its argument array (`[MAIN, …]`).
    const firstArg = /\[\s*([A-Za-z_$][\w$]*)/.exec(until(args.slice(args.indexOf(",") + 1), 0, ","))?.[1];
    if (ENTRY.test(args) || isEntry(first, m.index) || (firstArg !== undefined && isEntry(firstArg, m.index))) out.push({ kind: "spawn", args });
  }
  for (const m of t.matchAll(/\bCommand::new\s*\(/g)) {
    const chain = until(t, m.index, ";");
    const end = chain.search(/\.(?:spawn|output|status)\s*\(/);
    const seg = end === -1 ? chain : chain.slice(0, end);
    if (ENTRY.test(seg) || /\bself\.script\b|"--server-data"/.test(seg)) out.push({ kind: "rust", args: seg });
  }
  if (/import\(\s*src\(\s*["']main\.ts["']\s*\)\s*\)|(?:from\s*|import\(\s*)["'](?:\.\.\/)+src\/main\.ts["']/.test(t)) out.push({ kind: "inprocess", args: "" });
  return out;
}

/** Whether the expression `expr` of `text` is a pinned env. */
function resolves(text, expr, depth = 0) {
  if (depth > 6) return false;
  const e = expr.trim();
  if (pinSites(e).length > 0) return true;
  const t = uncommented(text);
  const ident = /^[A-Za-z_$][\w$.]*$/.exec(e)?.[0];
  if (ident !== undefined) {
    const def = new RegExp(`(?:const|let|var)\\s+${ident.replace(/[$.]/g, "\\$&")}\\s*(?::[^=]+)?=\\s*`).exec(t);
    return def !== null && resolves(text, until(t, def.index + def[0].length, ";\n"), depth + 1);
  }
  const call = /^([A-Za-z_$][\w$]*)\s*\(/.exec(e);
  if (call !== null) {
    const fn = new RegExp(`function\\s+${call[1]}\\s*\\(`).exec(t);
    if (fn !== null) {
      const body = t.slice(bodyStart(t, fn.index + fn[0].length - 1));
      const ret = /\breturn\s+/.exec(body.slice(0, closing(body, 0)));
      if (ret !== null && resolves(text, until(body, ret.index + ret[0].length, ";\n}"), depth + 1)) return true;
    }
    return resolves(text, e.slice(call[0].length, closing(e, call[0].length - 1)), depth + 1);
  }
  if (e.startsWith("{")) {
    const inner = e.slice(1, closing(e, 0));
    const spreads = [...inner.matchAll(/\.\.\.\s*([A-Za-z_$][\w$.]*)/g)];
    const last = spreads.at(-1);
    return last !== undefined && !/\.\.\./.test(inner.slice(last.index + 3)) && resolves(text, last[1], depth + 1);
  }
  return false;
}

/** Whether `site` (one of `launchSites(text)`) is pinned. */
export function pinned(text, site) {
  const t = uncommented(text);
  if (site.kind === "inprocess") return /process\.env\.FIN_SECRETS\s*=(?!=)\s*["']file["']/.test(t);
  if (pinSites(site.args).length > 0) return true;
  if (site.kind === "rust") return false;
  const opt = /\benv\s*:\s*/.exec(site.args);
  if (opt !== null) return resolves(text, until(site.args, opt.index + opt[0].length, ",}"));
  return /[{,]\s*env\s*[,}]/.test(site.args) && resolves(text, "env");
}

/** The relative imports of `text` from `path`, resolved to repo paths, with the names imported. */
function imports(path, text) {
  const out = [];
  for (const m of uncommented(text).matchAll(/import\s*(?:\{([^}]*)\}|\*\s+as\s+\w+|\w+)?\s*(?:,\s*\{([^}]*)\})?\s*from\s*["'](\.[^"']+)["']|import\(\s*["'](\.[^"']+)["']\s*\)/g)) {
    const rel = m[3] ?? m[4];
    const names = `${m[1] ?? ""},${m[2] ?? ""}`.split(",").map((n) => n.trim().split(/\s+as\s+/)[0]).filter(Boolean);
    out.push({ file: normalize(join(dirname(path), rel)).split("\\").join("/"), names });
  }
  return out;
}

/** The findings over `paths` (repo-relative) of the checkout at `root`. */
export function check(root, paths = [...walk(root)]) {
  const read = (p) => {
    try {
      return readFileSync(join(root, p), "utf8");
    } catch {
      return "";
    }
  };
  const out = [];
  for (const p of paths.filter((x) => VITEST_CONFIG.test(x))) if (pinSites(read(p)).length === 0) out.push(`TEST_SECRETS ${p}: a vitest config that does not pin FIN_SECRETS=file in its env`);
  const helperPins = (h) => {
    const text = read(h.file);
    const t = uncommented(text);
    const fn = new RegExp(`function\\s+${h.name}\\s*\\(`).exec(t);
    if (fn === null) return false;
    const start = bodyStart(t, fn.index + fn[0].length - 1);
    const body = t.slice(start, closing(t, start) + 1);
    const sites = launchSites(body);
    const opt = /\benv\s*:\s*/.exec(body);
    return sites.length > 0 ? sites.every((s) => pinned(text, s)) : opt !== null && resolves(text, until(body, opt.index + opt[0].length, ",}"));
  };
  const failing = new Set();
  const own = (path) => {
    const text = read(path);
    const problems = [];
    for (const s of launchSites(text)) if (!pinned(text, s) && !(s.kind === "inprocess" && STARTED_BY[path] !== undefined)) problems.push(`starts finisherd (${s.kind}) without FIN_SECRETS=file (its data key would stay in the OS keychain)`);
    const statement = /process\.env\.FIN_SECRETS\s*=(?!=)\s*["']file["']/.test(uncommented(text));
    for (const imp of imports(path, text)) {
      const file = [imp.file, `${imp.file}.ts`, `${imp.file}.mjs`].find((f) => existsSync(join(root, f))) ?? imp.file;
      const h = HELPERS.find((x) => x.file === file && imp.names.includes(x.name));
      if (h !== undefined) {
        if (!helperPins(h) && !statement) problems.push(`starts finisherd through ${h.file} ${h.name}, which does not pin FIN_SECRETS=file, without pinning it itself`);
      } else if (TEST_DIR.test(file) && launchSites(read(file)).length > 0 && !HELPERS.some((x) => x.file === file)) {
        problems.push(`imports ${file}, which starts finisherd: list it in HELPERS (check-test-secrets.mjs) so its callers are checked`);
      }
    }
    return problems;
  };
  for (const path of paths.filter(checked)) {
    const problems = own(path);
    if (problems.length > 0) failing.add(path);
    for (const p of problems) out.push(`TEST_SECRETS ${path}: ${p}`);
  }
  for (const [entry, by] of Object.entries(STARTED_BY)) if (paths.includes(entry) && failing.has(by)) out.push(`TEST_SECRETS ${entry}: started by ${by}, which does not pin FIN_SECRETS=file`);
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
