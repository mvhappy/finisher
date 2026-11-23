// The user's own Codex exec-policy `allow` rules (Gitea #290; owner decision 2026-11-23; spec
// §4.6). Codex 0.167.0 runs a command an exec-policy `allow` rule matches without asking anyone,
// in both modes, and outside its own sandbox when every segment matches (`bypass_sandbox`); the
// pin has no `-c` key to ignore the rules. The layer list follows the issue's reading of the
// pin's source (`core/src/exec_policy.rs` `policy_files()`: every enabled config layer's
// `rules/*.rules`, low to high; not re-checked here): the system layer (`/etc/codex`, off
// Windows), `<CODEX_HOME>/rules/` (where Codex's own "always allow" lands) and each enabled
// project layer's `.codex/rules/` (a `.codex` folder from the cwd up to the project root, enabled
// only when the project is trusted). All three are scanned.
//
// `detectAllowRules` counts those rules before each Codex process starts; the adapter refuses a
// manual-mode instance while any exists and gives an auto-mode instance `notice
// {execPolicyAdvisory}` once. **It fails closed and never executes Starlark:**
// - each `prefix_rule(` call is read as text (strings, comments and brackets skipped); it is not an
//   allow only when one top-level argument is exactly `decision="prompt"` or `decision="forbidden"`
//   (either quote), no other argument names `decision` and no argument mentions `prefix_rule`
//   (a nested call is counted on its own too). An omitted decision is Codex's allow;
// - a file that cannot be read, is over `MAX_BYTES`, has an unbalanced call, names `prefix_rule`
//   other than as a call (an alias) or `load`s another file counts as one allow;
// - a rules folder that cannot be listed counts as one allow, and so does an entry that is a link
//   or not a regular file: it is `lstat`ed, never read (a link to `auth.json` is never opened);
// - project folders: `ruleDirsOf` walks from the workspace up to the filesystem root. Codex stops
//   at the project root and skips an untrusted project, but the root depends on the user's
//   `project_root_markers` and the trust on their `config.toml`, which Finisher does not parse,
//   so every ancestor's `.codex/rules/` counts. The `.codex` that is the Codex home itself is read
//   once, as the home.
//
// This is the one read of the Codex home Finisher makes besides `stat`/`realpath` (spec §8.6.2):
// the listing of `rules/`, an `lstat` of each `*.rules` entry and the text of the regular ones,
// nothing else, never a credential file. Files are shown relative to the Codex home or the
// workspace, or as `system:<name>`; never as an absolute host path.
import { constants } from "node:fs";
import { lstat, open, readdir, realpath } from "node:fs/promises";
import { basename, dirname, isAbsolute, join, relative } from "node:path";
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { finError } from "../../errors.ts";

/** One rules file holding allows: its path relative to the Codex home or the workspace. */
export interface AllowRulesFile {
  readonly path: string;
  /** Where `path` is relative to. */
  readonly in: "system" | "codexHome" | "workspace";
  /** Allow rules found (a file that failed closed counts one). */
  readonly count: number;
  /** Why the file counts as one allow without being read through. */
  readonly failed?: "unreadable" | "unparseable";
}

export interface AllowRules {
  readonly files: readonly AllowRulesFile[];
  readonly total: number;
}

/** A rules file larger than this is not read: it counts as an allow. */
export const MAX_BYTES = 1 << 20;
/** Files named in an error or a notice. */
const FILES_CAP = 20;
const PATH_CAP = 200;

export const EXEC_POLICY_FIX = "Codex's own exec-policy allow rules would run commands without asking Finisher: remove them, or change them to decision=\"prompt\", or use auto mode";
const ADVISORY = "Codex's own exec-policy allow rules run matching commands without asking Finisher, possibly outside Codex's sandbox";

/** The folders whose `.codex/rules/` may load for a session: the workspace and every ancestor. */
export function ruleDirsOf(workspace: string): string[] {
  const out = [workspace];
  for (let d = workspace, up = dirname(d); up !== d; d = up, up = dirname(up)) out.push(up);
  return out;
}

/** Codex's system config folder on this OS (null: none known). */
export const systemCodexDir = (os: NodeJS.Platform = process.platform): string | null => (os === "win32" ? null : "/etc/codex");

export interface DetectOptions {
  /** The system layer's folder (default `systemCodexDir()`; null: none; tests). */
  readonly system?: string | null;
}

/** Counts the allow rules for a Codex home and a session's folders (`workspaceDirs[0]`: the workspace). */
export async function detectAllowRules(codexHome: string, workspaceDirs: readonly string[], o: DetectOptions = {}): Promise<AllowRules> {
  const files: AllowRulesFile[] = [];
  const home = await realpath(codexHome).catch(() => codexHome);
  const shown = (base: string, file: string) => {
    const r = relative(base, file);
    return isAbsolute(r) ? basename(file) : r;
  };
  const system = o.system === undefined ? systemCodexDir() : o.system;
  if (system !== null) files.push(...(await scanFolder(join(system, "rules"), (f) => ({ path: `system:${basename(f)}`, in: "system" }))));
  files.push(...(await scanFolder(join(codexHome, "rules"), (f) => ({ path: shown(codexHome, f), in: "codexHome" }))));
  const workspace = workspaceDirs[0];
  for (const dir of workspaceDirs) {
    const dot = join(dir, ".codex");
    if ((await realpath(dot).catch(() => dot)) === home) continue;
    files.push(...(await scanFolder(join(dot, "rules"), (f) => ({ path: shown(workspace ?? dir, f), in: "workspace" }))));
  }
  return { files, total: files.reduce((n, f) => n + f.count, 0) };
}

type Where = (file: string) => Pick<AllowRulesFile, "path" | "in">;

async function scanFolder(folder: string, where: Where): Promise<AllowRulesFile[]> {
  let names: string[];
  try {
    names = (await readdir(folder)).filter((n) => n.endsWith(".rules")).sort();
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    if (code === "ENOENT" || code === "ENOTDIR") return [];
    return [{ ...where(folder), count: 1, failed: "unreadable" }];
  }
  const out: AllowRulesFile[] = [];
  for (const name of names) {
    const file = join(folder, name);
    let text: string;
    try {
      // Never followed: a link or anything but a regular file is not read (fail closed).
      const st = await lstat(file);
      if (!st.isFile() || st.size > MAX_BYTES) throw new Error("not a regular file within the cap");
      const fh = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
      try {
        const buf = await fh.readFile();
        if (buf.length > MAX_BYTES) throw new Error("too large");
        text = buf.toString("utf8");
      } finally {
        await fh.close();
      }
    } catch {
      out.push({ ...where(file), count: 1, failed: "unreadable" });
      continue;
    }
    const n = countAllows(text);
    if (n === null) out.push({ ...where(file), count: 1, failed: "unparseable" });
    else if (n > 0) out.push({ ...where(file), count: n });
  }
  return out;
}

const IDENT = /[A-Za-z0-9_]/;
const DECIDED = /^decision\s*=\s*(?:"(?:prompt|forbidden)"|'(?:prompt|forbidden)')$/;
const NAMES_DECISION = /^decision\s*=/;

/**
 * The allow rules in one file's text, read as text: each `prefix_rule(...)` call without a
 * literal `prompt` or `forbidden` decision. Null: the text cannot be read through (fail closed).
 */
export function countAllows(text: string): number | null {
  let i = 0;
  let count = 0;
  while (i < text.length) {
    const c = text[i]!;
    if (c === "#") {
      i = lineEnd(text, i);
      continue;
    }
    if (c === '"' || c === "'") {
      const end = stringEnd(text, i);
      if (end === null) return null;
      i = end;
      continue;
    }
    if (IDENT.test(c)) {
      let j = i;
      while (j < text.length && IDENT.test(text[j]!)) j++;
      const word = text.slice(i, j);
      if (word === "load") return null;
      if (word === "prefix_rule") {
        let k = j;
        while (k < text.length && /\s/.test(text[k]!)) k++;
        if (text[k] !== "(") return null;
        const args = callArgs(text, k);
        if (args === null) return null;
        // A call with another `prefix_rule` in its arguments is an allow whatever its decision; the
        // scan goes on inside the arguments, so each nested call is counted on its own as well.
        if (!decided(args.args) || args.args.some(mentionsPrefixRule)) count++;
        i = k + 1;
        continue;
      }
      i = j;
      continue;
    }
    i++;
  }
  return count;
}

/** Whether an argument's code (strings and comments left out) names `prefix_rule`; unreadable: yes. */
function mentionsPrefixRule(arg: string): boolean {
  let code = "";
  for (let k = 0; k < arg.length; ) {
    const c = arg[k]!;
    if (c === "#") {
      k = lineEnd(arg, k);
      code += " ";
    } else if (c === '"' || c === "'") {
      const end = stringEnd(arg, k);
      if (end === null) return true;
      k = end;
      code += " ";
    } else {
      code += c;
      k++;
    }
  }
  return /(?:^|[^A-Za-z0-9_])prefix_rule(?![A-Za-z0-9_])/.test(code);
}

/** A call's decision is literal and not an allow. */
function decided(args: readonly string[]): boolean {
  const named = args.filter((a) => NAMES_DECISION.test(a));
  return named.length === 1 && DECIDED.test(named[0]!);
}

const lineEnd = (text: string, i: number): number => {
  const n = text.indexOf("\n", i);
  return n === -1 ? text.length : n + 1;
};

/** The index after the string literal opening at `i` (single, triple; escapes kept); null: unclosed. */
function stringEnd(text: string, i: number): number | null {
  const q = text[i]!;
  const triple = text.startsWith(q.repeat(3), i);
  const close = triple ? q.repeat(3) : q;
  for (let k = i + close.length; k < text.length; k++) {
    if (text[k] === "\\") {
      k++;
      continue;
    }
    if (!triple && text[k] === "\n") return null;
    if (text.startsWith(close, k)) return k + close.length;
  }
  return null;
}

/** A call's top-level arguments (trimmed, comments dropped) from its `(` at `open`; null: unbalanced. */
function callArgs(text: string, open: number): { args: string[]; end: number } | null {
  const args: string[] = [];
  let depth = 0;
  let cur = "";
  for (let k = open; k < text.length; ) {
    const c = text[k]!;
    if (c === "#") {
      k = lineEnd(text, k);
      continue;
    }
    if (c === '"' || c === "'") {
      const end = stringEnd(text, k);
      if (end === null) return null;
      cur += text.slice(k, end);
      k = end;
      continue;
    }
    if (c === "(" || c === "[" || c === "{") {
      depth++;
      if (depth > 1) cur += c;
    } else if (c === ")" || c === "]" || c === "}") {
      depth--;
      if (depth === 0) {
        if (c !== ")") return null;
        if (cur.trim() !== "") args.push(cur.trim());
        return { args, end: k + 1 };
      }
      cur += c;
    } else if (c === "," && depth === 1) {
      args.push(cur.trim());
      cur = "";
    } else cur += c;
    k++;
  }
  return null;
}

const capped = (r: AllowRules) => r.files.slice(0, FILES_CAP).map((f) => ({ ...f, path: f.path.slice(0, PATH_CAP) }));

/** Manual mode's refusal while any allow exists (owner, 2026-11-23). */
export function execPolicyRefusal(r: AllowRules): FinError {
  return finError("PROVIDER_UNAVAILABLE", `Codex has ${r.total} exec-policy allow rule${r.total === 1 ? "" : "s"} that would run commands without asking Finisher`, { harness: "codex", reason: "execPolicyAllow", count: r.total, files: capped(r) }, EXEC_POLICY_FIX);
}

/** Auto mode's notice (once per instance). */
export function execPolicyAdvisory(r: AllowRules): ProviderEvent {
  return { type: "notice", name: "execPolicyAdvisory", details: { harness: "codex", count: r.total, files: capped(r), message: ADVISORY } };
}
