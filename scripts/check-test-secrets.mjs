// Test servers keep their secrets in files (5B Decision 4; 6F Task 25, media spec §31.1). A
// finisherd in `FIN_SECRETS=auto` stores its data key and identity in the OS keychain (Windows'
// Credential Manager, the macOS Keychain, the Secret Service) under the service `finisher`, and
// nothing removes them with a run's folders: on a Windows host hundreds of test servers filled the
// user's store until no entry could be added.
//
// In test tooling (`TOOLING`; shipped code is never checked: a launch there is the product's):
// - every launch of finisherd (a `spawn`/`execFile` of its `main.ts`, of `serverCommand`'s command,
//   by the nearest binding of the name, or `serve` imported in process from `server.ts`) needs its
//   own pin (`FORMS`).
//   An env is followed through `const` definitions and an options object, a pinning constant spread
//   last, the file's functions that return a pinned env, and a parameter of the file's own function
//   when every call in the file passes a pinned value there. In a file vitest runs, `process.env`
//   is pinned (every vitest config pins it, or extends one that does);
// - a call of a launcher helper (`HELPERS`) is a launch: pinned by the helper (its own default
//   resolved outside vitest), or by the caller (a statement pin, or a pinned argument at the
//   helper's env parameter); a file of the test folders that a checked file outside vitest imports
//   and that starts finisherd must be listed, so a new helper cannot hide a launch;
// - entry scripts only ever started by a pinned launcher are `STARTED_BY` it;
// - `finisherd --help` starts no server (the console prints its help before it resolves the
//   server data) and is not a launch; `--version` is: finisherd serves on any leading flag.
// Limits: Rust is checked per `Command::new` chain only (a pinned `.env` with no `.envs` or
// `.env_clear` after it); an env that reaches a spawn through another file's function, other than a
// listed helper, is not followed. Each finding is `TEST_SECRETS <path>: <what>`.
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

/** The pins accepted, as the findings list them. */
export const FORMS =
  'accepted: an env object whose FIN_SECRETS: "file" no later spread overrides (inline, in an options object or a const), a pinning constant spread last, a function of the file returning such an env, process.env.FIN_SECRETS = "file", a pinned argument at a helper\'s env parameter, or (Rust) .env("FIN_SECRETS", "file") after any .envs';

/** Test tooling: the paths checked. */
const TOOLING = [
  /^scripts\//, /^crates\/[^/]+\/tests\//, /^crates\/[^/]+\/src\/(?:.*\/)?tests?(?:\/|\.rs$)/, /^packages\/preview\/harness\//, /^packages\/eval\//, /^apps\/[^/]+\/scripts\//, /^apps\/[^/]+\/test\//,
  // The client and desktop packages keep tests beside their sources too (client.vitest.config.ts).
  /^packages\/client-core\/test\//, /^(?:packages\/client-core|apps\/[^/]+)\/src\/.*\.test\.tsx?$/,
];
/** Files vitest runs, whose `process.env` its configs pin. */
const VITEST_RUN = /^(?:apps|packages)\/[^/]+\/test\/|\.test\.(?:mjs|cjs|js|ts|tsx)$/;
const VITEST_CONFIG = /(?:^|\/)[^/]*vitest\.config\.(?:ts|mts|mjs|js)$/;

/** Whether `path` (repo-relative, "/") is test tooling to check. */
export function checked(path) {
  if (!/\.(?:mjs|cjs|js|ts|tsx|rs)$/.test(path) || VITEST_CONFIG.test(path)) return false;
  if (path === "scripts/check-test-secrets.mjs" || path === "scripts/check-test-secrets.test.mjs") return false;
  return TOOLING.some((r) => r.test(path));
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

/** The top-level comma-separated parts of `t`. */
function parts(t) {
  const out = [];
  for (let i = 0; i <= t.length; ) {
    const p = until(t, i, ",");
    out.push(p.trim());
    i += p.length + 1;
  }
  return out.filter((p, k, a) => p !== "" || k < a.length - 1);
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

/** The pins in `text` that nothing after them can override. */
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
/** In `apps/finisherd/`, a path to `main.ts` relative to the file's folder. */
const RELATIVE_ENTRY = /["'](?:\.\.\/)+src\/main\.ts["']/;
const STATEMENT = /process\.env\.FIN_SECRETS\s*=(?!=)\s*["']file["']/;

/** The launches of finisherd in `text` (of `path`): `{kind, at, args}` (`args`: the call's text). */
export function launchSites(text, path = "") {
  const t = uncommented(text);
  const entry = (s) => ENTRY.test(s) || (path.startsWith("apps/finisherd/") && RELATIVE_ENTRY.test(s));
  const bindings = [];
  for (const m of t.matchAll(/(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=;]+)?=\s*([^;\n]*)/g)) bindings.push({ at: m.index, name: m[1], entry: entry(m[2]) });
  for (const m of t.matchAll(/(?:const|let|var)\s*\[\s*([A-Za-z_$][\w$]*)[^\]]*\]\s*=\s*([^;\n]*)/g)) bindings.push({ at: m.index, name: m[1], entry: /\bserverCommand\s*\(/.test(m[2]) });
  for (const m of t.matchAll(/\(([^()]*)\)\s*(?::[^{=]+)?(?:=>|\{)/g)) for (const n of m[1].split(",")) {
    const name = /^\s*\.{0,3}([A-Za-z_$][\w$]*)/.exec(n)?.[1];
    if (name !== undefined) bindings.push({ at: m.index, name, entry: false });
  }
  const isEntry = (name, at) => bindings.filter((b) => b.name === name && b.at < at).sort((a, b) => b.at - a.at)[0]?.entry === true;
  const out = [];
  for (const m of t.matchAll(/\b(?:spawn|spawnSync|execFile|execFileSync|fork)\s*\(/g)) {
    const open = m.index + m[0].length - 1;
    const args = t.slice(open + 1, closing(t, open));
    const [program = "", list = ""] = parts(args);
    const elements = list.startsWith("[") ? parts(list.slice(1, closing(list, 0))) : [];
    const first = elements[0] ?? "";
    if (!(entry(args) || isEntry(program, m.index) || isEntry(first, m.index))) continue;
    // `finisherd --help` prints the console's help and exits before it resolves the server data.
    const after = elements.slice(elements.findIndex((e) => entry(e) || isEntry(e, m.index)) + 1);
    if (after.length > 0 && after.every((e) => /^["'](?:--help|-h)["']$/.test(e))) continue;
    out.push({ kind: "spawn", at: m.index, args });
  }
  for (const m of t.matchAll(/\bCommand::new\s*\(/g)) {
    const chain = until(t, m.index, ";");
    const end = chain.search(/\.(?:spawn|output|status)\s*\(/);
    const seg = end === -1 ? chain : chain.slice(0, end);
    if (entry(seg) || /\bself\.script\b|"--server-data"/.test(seg)) out.push({ kind: "rust", at: m.index, args: seg });
  }
  if (/import\(\s*src\(\s*["']server\.ts["']\s*\)\s*\)|(?:from\s*|import\(\s*)["'](?:\.\.\/)+src\/server\.ts["']/.test(t)) out.push({ kind: "inprocess", at: 0, args: "" });
  return out;
}

/** The function of `t` enclosing `at`: `{name, params, start}` or undefined. */
function enclosing(t, at) {
  let best;
  for (const m of t.matchAll(/function\s+([A-Za-z_$][\w$]*)\s*\(/g)) {
    const paren = m.index + m[0].length - 1;
    const start = bodyStart(t, paren);
    if (start !== -1 && start < at && closing(t, start) > at && (best === undefined || start > best.start)) best = { name: m[1], params: parts(t.slice(paren + 1, closing(t, paren))), start };
  }
  return best;
}

const paramName = (p) => /^\s*\.{0,3}([A-Za-z_$][\w$]*)/.exec(p)?.[1];
const paramDefault = (p) => {
  const i = until(p, 0, "=").length;
  return i < p.length ? p.slice(i + 1) : undefined;
};

/** Whether the expression `expr`, at `at` in `text`, is a pinned env (`vitest`: `process.env` is pinned there). */
function resolves(text, expr, at, vitest, depth = 0) {
  if (depth > 8) return false;
  const e = expr.trim();
  if (pinSites(e).length > 0) return true;
  if (vitest && /^process\.env$/.test(e)) return true;
  const t = uncommented(text);
  const ident = /^[A-Za-z_$][\w$.]*$/.exec(e)?.[0];
  if (ident !== undefined) {
    const defs = [...t.matchAll(new RegExp(`(?:const|let|var)\\s+${ident.replace(/[$.]/g, "\\$&")}\\s*(?::[^=]+)?=\\s*`, "g"))].filter((d) => d.index < at || at === Infinity);
    const def = defs.at(-1);
    if (def !== undefined) return resolves(text, until(t, def.index + def[0].length, ";\n"), def.index, vitest, depth + 1);
    // `const { A: _a, ...X } = source`: X is the source without the named keys (FIN_SECRETS must not be one).
    const rest = [...t.matchAll(new RegExp(`(?:const|let|var)\\s*\\{([^}]*)\\.\\.\\.\\s*${ident.replace(/[$.]/g, "\\$&")}\\s*\\}\\s*=\\s*`, "g"))].filter((d) => d.index < at || at === Infinity).at(-1);
    if (rest !== undefined) return !/\bFIN_SECRETS\b/.test(rest[1]) && resolves(text, until(t, rest.index + rest[0].length, ";\n"), rest.index, vitest, depth + 1);
    // A parameter of the enclosing function: its default (where a call leaves it out) and every
    // call of the function in the file must be pinned.
    const fn = at === Infinity ? undefined : enclosing(t, at);
    const k = fn?.params.findIndex((p) => paramName(p) === ident) ?? -1;
    if (fn === undefined || k === -1) return false;
    const calls = [...t.matchAll(new RegExp(`(?<![\\w$.])${fn.name}\\s*\\(`, "g"))].filter((c) => !/function\s*$/.test(t.slice(0, c.index)));
    if (calls.length === 0) return false;
    const dflt = paramDefault(fn.params[k]);
    return calls.every((c) => {
      const open = c.index + c[0].length - 1;
      const arg = parts(t.slice(open + 1, closing(t, open)))[k];
      return arg !== undefined && arg !== "" ? resolves(text, arg, c.index, vitest, depth + 1) : dflt !== undefined && resolves(text, dflt, c.index, vitest, depth + 1);
    });
  }
  const call = /^([A-Za-z_$][\w$]*)\s*\(/.exec(e);
  if (call !== null) {
    const fn = new RegExp(`function\\s+${call[1]}\\s*\\(`).exec(t);
    if (fn !== null) {
      const body = t.slice(bodyStart(t, fn.index + fn[0].length - 1));
      const ret = /\breturn\s+/.exec(body.slice(0, closing(body, 0)));
      if (ret !== null && resolves(text, until(body, ret.index + ret[0].length, ";\n}"), Infinity, vitest, depth + 1)) return true;
    }
    return resolves(text, e.slice(call[0].length, closing(e, call[0].length - 1)), at, vitest, depth + 1);
  }
  if (e.startsWith("{")) {
    const inner = e.slice(1, closing(e, 0));
    const env = parts(inner).find((p) => /^env\s*(?::|$)/.test(p));
    if (env !== undefined) return resolves(text, env === "env" ? "env" : env.replace(/^env\s*:\s*/, ""), at, vitest, depth + 1);
    const spreads = [...inner.matchAll(/\.\.\.\s*([A-Za-z_$][\w$.]*)/g)];
    const last = spreads.at(-1);
    return last !== undefined && !/\.\.\./.test(inner.slice(last.index + 3)) && resolves(text, last[1], at, vitest, depth + 1);
  }
  return false;
}

/** Whether `site` (one of `launchSites(text)`) is pinned (`vitest`: the file is one vitest runs). */
export function pinned(text, site, vitest = false) {
  const t = uncommented(text);
  if (site.kind === "inprocess") return vitest || STATEMENT.test(t);
  if (pinSites(site.args).length > 0) return true;
  if (site.kind === "rust") return false;
  const opts = parts(site.args)[2];
  if (opts === undefined) return vitest || STATEMENT.test(t);
  // The options: an object literal (`env:` or shorthand) or a name bound to one.
  return resolves(text, opts.startsWith("{") ? opts : opts, site.at, vitest);
}

/** The relative imports of `text` from `path`, resolved to repo paths, with the names imported. */
function imports(path, text) {
  const out = [];
  for (const m of uncommented(text).matchAll(/import\s*(?:\{([^}]*)\}|\*\s+as\s+\w+|(\w+))?\s*(?:,\s*\{([^}]*)\})?\s*from\s*["'](\.[^"']+)["']|import\(\s*["'](\.[^"']+)["']\s*\)/g)) {
    const rel = m[4] ?? m[5];
    const names = `${m[1] ?? ""},${m[3] ?? ""}`.split(",").map((n) => n.trim().split(/\s+as\s+/)[0]).filter(Boolean);
    out.push({ file: normalize(join(dirname(path), rel)).split("\\").join("/"), names, default: m[2] });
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
  const resolve = (f) => [f, `${f}.ts`, `${f}.mjs`].find((x) => existsSync(join(root, x))) ?? f;
  const out = [];
  const configPins = (p, seen = new Set()) => {
    if (seen.has(p)) return false;
    seen.add(p);
    const text = read(p);
    if (pinSites(text).length > 0) return true;
    // `mergeConfig(root, …)` or `extends: "<config>"` with a config that pins.
    const t = uncommented(text);
    const base = imports(p, text).find((i) => VITEST_CONFIG.test(resolve(i.file)) && i.default !== undefined && new RegExp(`mergeConfig\\(\\s*${i.default}\\b`).test(t));
    const ext = /\bextends\s*:\s*["']([^"']+)["']/.exec(t)?.[1];
    const target = base !== undefined ? resolve(base.file) : ext !== undefined ? normalize(join(dirname(p), ext)).split("\\").join("/") : undefined;
    return target !== undefined && configPins(target, seen);
  };
  for (const p of paths.filter((x) => VITEST_CONFIG.test(x))) if (!configPins(p)) out.push(`TEST_SECRETS ${p}: a vitest config that does not pin FIN_SECRETS=file in its env (nor extends one that does)`);
  const helper = (h) => {
    const text = read(h.file);
    const t = uncommented(text);
    const fn = new RegExp(`function\\s+${h.name}\\s*\\(`).exec(t);
    if (fn === null) return undefined;
    const paren = fn.index + fn[0].length - 1;
    const params = parts(t.slice(paren + 1, closing(t, paren)));
    const start = bodyStart(t, paren);
    const body = t.slice(start, closing(t, start) + 1);
    const end = closing(t, start);
    const sites = launchSites(text, h.file).filter((s) => s.at > start && s.at < end);
    const envOf = (s) => /\benv\s*:\s*([A-Za-z_$][\w$]*)\b|[{,]\s*(env)\s*[,}]/.exec(s.args);
    const opt = /\benv\s*:\s*/.exec(body);
    // Pinned by itself outside vitest (its own default included), or else at which parameter the caller's env arrives.
    const pins = sites.length > 0 ? sites.every((s) => pinned(text, s, false)) : opt !== null && resolves(text, until(body, opt.index + opt[0].length, ",}"), start, false);
    const name = sites.map(envOf).find(Boolean);
    const at = name ? params.findIndex((p) => paramName(p) === (name[1] ?? name[2])) : -1;
    return { pins, at };
  };
  const failing = new Set();
  for (const path of paths.filter(checked)) {
    const text = read(path);
    const vitest = VITEST_RUN.test(path);
    const t = uncommented(text);
    const problems = [];
    for (const s of launchSites(text, path)) {
      if (pinned(text, s, vitest) || (s.kind === "inprocess" && STARTED_BY[path] !== undefined)) continue;
      // A listed helper's own launch whose env is its parameter: its callers are checked instead.
      const fn = enclosing(t, s.at);
      if (fn !== undefined && HELPERS.some((h) => h.file === path && h.name === fn.name)) continue;
      problems.push(`starts finisherd (${s.kind}) without FIN_SECRETS=file (its data key would stay in the OS keychain); ${FORMS}`);
    }
    for (const imp of imports(path, text)) {
      const file = resolve(imp.file);
      const h = HELPERS.find((x) => x.file === file && imp.names.includes(x.name));
      if (h !== undefined) {
        const info = helper(h);
        if (info === undefined || info.pins || STATEMENT.test(t) || vitest) continue;
        const calls = [...t.matchAll(new RegExp(`(?<![\\w$.])${h.name}\\s*\\(`, "g"))];
        const ok = calls.length > 0 && calls.every((c) => {
          const open = c.index + c[0].length - 1;
          const arg = parts(t.slice(open + 1, closing(t, open)))[info.at];
          return info.at !== -1 && arg !== undefined && resolves(text, arg, c.index, vitest);
        });
        if (!ok) problems.push(`starts finisherd through ${h.file} ${h.name}, which does not pin FIN_SECRETS=file, without pinning it itself; ${FORMS}`);
      } else if (!vitest && VITEST_RUN.test(file) && launchSites(read(file), file).length > 0 && !HELPERS.some((x) => x.file === file)) {
        problems.push(`imports ${file}, which starts finisherd: list it in HELPERS (check-test-secrets.mjs) so its callers are checked`);
      }
    }
    if (problems.length > 0) failing.add(path);
    for (const p of problems) out.push(`TEST_SECRETS ${path}: ${p}`);
  }
  // An entry's launcher must pin by itself: its own launches and the helpers it lists.
  const launcherPins = (by) => !failing.has(by) && HELPERS.filter((h) => h.file === by).every((h) => helper(h)?.pins === true);
  for (const [entry, by] of Object.entries(STARTED_BY)) if (paths.includes(entry) && !launcherPins(by)) out.push(`TEST_SECRETS ${entry}: started by ${by}, which does not pin FIN_SECRETS=file`);
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
