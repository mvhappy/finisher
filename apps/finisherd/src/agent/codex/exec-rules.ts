// The user's own Codex exec-policy `allow` rules (Gitea #290; owner decision 2026-11-23; spec
// §7.4). Codex 0.167.0 runs a command an exec-policy `allow` rule matches without asking anyone,
// in both modes, and outside its own sandbox when every segment matches (`bypass_sandbox`); the
// pin has no `-c` key to ignore the rules. The layer list follows the issue's reading of the
// pin's source (`core/src/exec_policy.rs` `policy_files()`: every enabled config layer's
// `rules/*.rules`, low to high; not re-checked here): the system layer (`/etc/codex`, on Windows
// `%ProgramData%\OpenAI\Codex`), `<CODEX_HOME>/rules/` (where Codex's own "always allow" lands)
// and each enabled project layer's `.codex/rules/` (a `.codex` folder from the cwd up to the
// project root, enabled only when the project is trusted). All three are scanned.
//
// `detectAllowRules` counts those rules before each Codex process starts; the adapter refuses a
// manual-mode instance while any exists and gives an auto-mode instance `notice
// {execPolicyAdvisory}` once. **It fails closed and never executes Starlark:**
// - a file is read as a strict whitelist (`exec-rules-parse.ts`): only plain `prefix_rule(...)`
//   calls of literals; anything else makes the file count as one allow (`unparseable`);
// - a file that cannot be read or is over `MAX_BYTES` counts as one allow (`unreadable`);
// - a rules folder that cannot be listed counts as one allow. Entries in `rules/` are `lstat`ed;
//   a link entry or a non-regular one is not opened and counts as one allow (a link to
//   `auth.json` is never read). The open is `O_NOFOLLOW | O_NONBLOCK` and the handle is `fstat`ed;
// - project folders: `ruleDirsOf` walks from the workspace up to the filesystem root, for both
//   the workspace as given (Codex's `thread/start` cwd) and as resolved, each folder once. Codex
//   stops at the project root and skips an untrusted project, but the root depends on the user's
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
import { basename, dirname, isAbsolute, join, relative, win32 } from "node:path";
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { countAllows } from "./exec-rules-parse.ts";

export { countAllows } from "./exec-rules-parse.ts";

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

export const EXEC_POLICY_FIX = "Codex's own exec-policy allow rules would run commands without asking Finisher: remove them (and any linked or unreadable rules file), or change them to decision=\"prompt\", or use auto mode";
const ADVISORY = "Codex's own exec-policy allow rules run matching commands without asking Finisher, possibly outside Codex's sandbox";

/** The folders whose `.codex/rules/` may load for a session: the workspace and every ancestor. */
export function ruleDirsOf(workspace: string): string[] {
  const out = [workspace];
  for (let d = workspace, up = dirname(d); up !== d; d = up, up = dirname(up)) out.push(up);
  return out;
}

/** Codex's system config folder on this OS (null: none known). */
export function systemCodexDir(os: NodeJS.Platform = process.platform, env: Readonly<Record<string, string | undefined>> = process.env): string | null {
  if (os !== "win32") return "/etc/codex";
  const data = env.ProgramData ?? env.PROGRAMDATA;
  return data === undefined || data === "" ? null : win32.join(data, "OpenAI", "Codex");
}

export interface DetectOptions {
  /** The system layer's folder (default `systemCodexDir()`; null: none; tests). */
  readonly system?: string | null;
}

/**
 * Counts the allow rules for a Codex home and a session's workspaces (the one Codex is given as
 * its cwd and the resolved one): each workspace's folders and ancestors, every folder once.
 */
export async function detectAllowRules(codexHome: string, workspaces: readonly string[], o: DetectOptions = {}): Promise<AllowRules> {
  const files: AllowRulesFile[] = [];
  const home = await realpath(codexHome).catch(() => codexHome);
  const shown = (base: string, file: string) => {
    const r = relative(base, file);
    return isAbsolute(r) ? basename(file) : r;
  };
  const system = o.system === undefined ? systemCodexDir() : o.system;
  if (system !== null) files.push(...(await scanFolder(join(system, "rules"), (f) => ({ path: `system:${basename(f)}`, in: "system" }))));
  files.push(...(await scanFolder(join(codexHome, "rules"), (f) => ({ path: shown(codexHome, f), in: "codexHome" }))));
  const done = new Set<string>([home]);
  for (const workspace of new Set(workspaces)) {
    for (const dir of ruleDirsOf(workspace)) {
      const dot = join(dir, ".codex");
      const real = await realpath(dot).catch(() => dot);
      if (done.has(real) || done.has(dot)) continue;
      done.add(real).add(dot);
      files.push(...(await scanFolder(join(dot, "rules"), (f) => ({ path: shown(workspace, f), in: "workspace" }))));
    }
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
      // A link entry or anything but a regular file is not opened (fail closed); the handle is
      // checked again, so a swap after the `lstat` (a FIFO, a device) is not read either.
      const st = await lstat(file);
      if (!st.isFile() || st.size > MAX_BYTES) throw new Error("not a regular file within the cap");
      const fh = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
      try {
        const fst = await fh.stat();
        if (!fst.isFile() || fst.size > MAX_BYTES) throw new Error("not a regular file within the cap");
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

const capped = (r: AllowRules) => r.files.slice(0, FILES_CAP).map((f) => ({ ...f, path: f.path.slice(0, PATH_CAP) }));

/** Manual mode's refusal while any allow exists (owner, 2026-11-23). */
export function execPolicyRefusal(r: AllowRules): FinError {
  return finError("PROVIDER_UNAVAILABLE", `Codex has ${r.total} exec-policy allow rule${r.total === 1 ? "" : "s"} that would run commands without asking Finisher`, { harness: "codex", reason: "execPolicyAllow", count: r.total, files: capped(r) }, EXEC_POLICY_FIX);
}

/** Auto mode's notice (once per instance). */
export function execPolicyAdvisory(r: AllowRules): ProviderEvent {
  return { type: "notice", name: "execPolicyAdvisory", details: { harness: "codex", count: r.total, files: capped(r), message: ADVISORY } };
}
