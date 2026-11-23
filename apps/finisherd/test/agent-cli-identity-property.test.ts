// The alias class as one property (owner, 2026-11-16): whatever a spelling looks like, a request
// whose path resolves (by stat identity) to a protected file, or into a protected folder outside its
// read exceptions, is refused; a search rooted at any spelling of a protected folder or of one of
// its ancestors is refused; and the read exceptions and the workspace stay allowed through their
// own aliases. Spellings are generated (fast-check, fixed seed) per OS: symlink chains to the file
// and to its folders, hard links, `..` detours, doubled separators, a bind-mount/firmlink stand-in
// (`aliasMount`); Linux `/proc/self/root` and `/proc/self/cwd`; darwin case, NFD, `/System/Volumes/
// Data`, `/.vol/<dev>/<ino>`, `/.resolve/1/`; win32 case, `\\?\`, `\\localhost\<drive>$`, volume
// GUID paths, 8.3 short names where enabled, junction chains, `::$DATA`. The truth is the file
// system's own answer (`fileId`, `realpath`), never the guard's. Runs natively on every OS (the
// native config); a spelling this host cannot open is left out, never guessed.
import { spawnSync } from "node:child_process";
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, sep } from "node:path";
import fc from "fast-check";
import { afterAll, beforeAll, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, encodeProjectPath, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { aliasMount } from "./support/alias-mount.ts";

const HOST = process.platform;
const SEED = 20261116;
let root: string, home: string, cfg: string, ws: string, rule: CliHomeRule, aliases: string;
let n = 0;
/** Each fixture path's 8.3 name (Windows, where the volume has them on), else undefined. */
let shortNames: Map<string, string> | undefined;

/**
 * Every path's short name through `Scripting.FileSystemObject` (Windows PC run at f206c76a: `cmd`'s
 * `for … %~sI` got Node's argument quoting and echoed the long name, so the case skipped silently).
 * The paths go in by environment, never through a command line. The parsed array is
 * parenthesised: Windows PowerShell 5.1 otherwise pipes it as one object (PC run at 231732dc), and
 * the run fails on any error, a stderr line or a count that differs from the paths'.
 */
function shortNamesOf(paths: readonly string[]): string[] {
  const script = "$ErrorActionPreference = 'Stop'; $fso = New-Object -ComObject Scripting.FileSystemObject; ($env:FIN_PATHS | ConvertFrom-Json) | ForEach-Object { if (Test-Path -LiteralPath $_ -PathType Leaf) { $fso.GetFile($_).ShortPath } else { $fso.GetFolder($_).ShortPath } }";
  const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8", env: { ...process.env, FIN_PATHS: JSON.stringify(paths) } });
  if (r.status !== 0 || r.stderr.trim() !== "") throw new Error(`short names (exit ${r.status}): ${r.stderr}`);
  const out = r.stdout.split(/\r?\n/).filter((l) => l !== "");
  if (out.length !== paths.length) throw new Error(`short names: ${out.length} lines for ${paths.length} paths`);
  return out;
}
const put = (p: string) => (mkdirSync(dirname(p), { recursive: true }), writeFileSync(p, "DUMMY-PROP"), p);
const fixture: { protectedFiles: string[]; allowed: string[]; folders: string[]; searches: string[] } = { protectedFiles: [], allowed: [], folders: [], searches: [] };

beforeAll(async () => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-cli-prop-")));
  home = join(root, "hôme");
  cfg = join(home, ".claude");
  ws = join(root, "P", "workspace", "S1");
  aliases = join(root, "aliases");
  mkdirSync(ws, { recursive: true });
  mkdirSync(aliases);
  fixture.protectedFiles = [join(cfg, ".credentials.json"), join(home, ".claude.json"), join(home, ".codex", "auth.json"), join(home, ".config", "anthropic", "credentials", "default.json"), join(cfg, "ide", "1.lock"), join(cfg, "projects", "other", "t.jsonl")].map(put);
  fixture.allowed = [join(cfg, "skills", "x", "SKILL.md"), join(cfg, "projects", encodeProjectPath(ws), "r.txt"), join(ws, "a.txt")].map(put);
  fixture.folders = [cfg, join(home, ".codex"), join(home, ".config", "anthropic")];
  fixture.searches = [cfg, home, root, join(home, ".codex"), join(cfg, "projects")];
  rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, HOST === "win32" ? { USERPROFILE: home } : { HOME: home }))!, ws, HOST);
  if (HOST === "win32") {
    // On only where the fixture root (a name past 8.3) has a short name of its own.
    const [rootShort] = shortNamesOf([root]);
    if (rootShort !== undefined && rootShort.toLowerCase() !== root.toLowerCase()) {
      const targets = [...fixture.protectedFiles, ...fixture.allowed, ...fixture.searches];
      const shorts = shortNamesOf(targets);
      shortNames = new Map(targets.map((p, i) => [p, shorts[i]!]));
    } else console.log("8.3 names are off on this volume: the `short` spellings are not generated");
  }
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

/** A spelling of `target`, with the env that answers for it and whether the guard refuses it by design whatever it names. */
type Spelled = { readonly path: string; readonly env: PathEnv; readonly kind: string; readonly refusedByForm: boolean; readonly via?: string };
const ancestors = (p: string) => {
  const out = [p];
  for (let a = dirname(p); a.length >= root.length && a !== dirname(a); a = dirname(a)) out.push(a);
  return out;
};
const rest = (from: string, p: string) => relative(from, p);
const joined = (a: string, r: string) => (r === "" ? a : join(a, r));

function spell(kind: string, target: string, pick: number): Spelled | undefined {
  const env = hostEnv();
  const ups = ancestors(target);
  const anc = ups[pick % ups.length]!;
  const k = `${n++}`;
  switch (kind) {
    case "direct":
      return { path: target, env, kind, refusedByForm: false };
    case "dupsep": {
      const parts = target.split(sep);
      const i = 1 + (pick % (parts.length - 1));
      return { path: [...parts.slice(0, i), "", ...parts.slice(i)].join(sep), env, kind, refusedByForm: false };
    }
    case "detour":
      return { path: joined(join(root, "P", ".."), rest(root, target)), env, kind, refusedByForm: false };
    case "symchain": {
      const depth = 1 + (pick % 3);
      let prev = anc;
      for (let d = 0; d < depth; d++) {
        const l = join(aliases, `l${k}-${d}`);
        try {
          symlinkSync(prev, l, HOST === "win32" ? "junction" : undefined);
        } catch {
          return undefined;
        }
        prev = l;
      }
      if (HOST === "win32" && anc === target) return undefined; // a junction names a folder only
      return { path: joined(prev, rest(anc, target)), env, kind, refusedByForm: false };
    }
    case "hardlink": {
      const h = join(aliases, `h${k}`);
      try {
        linkSync(target, h);
      } catch {
        return undefined;
      }
      return { path: h, env, kind, refusedByForm: false };
    }
    case "mount": {
      if (anc === target) return undefined;
      const at = join(aliases, `m${k}`);
      return { path: joined(at, rest(anc, target)), env: aliasMount(env, at, anc), kind, refusedByForm: false, via: anc };
    }
    case "procRoot":
      return HOST === "linux" ? { path: `/proc/self/root${target}`, env, kind, refusedByForm: true } : undefined;
    case "procCwd":
      // Concatenated, not `join`ed: `join` folds the `..` lexically, so from a working directory
      // deeper than `/proc/self/cwd` it walks past `/` and names nothing (or the target itself).
      // The kernel resolves each `..` after following the magic link, from the real cwd.
      return HOST === "linux" ? { path: `/proc/self/cwd/${relative(process.cwd(), target)}`, env, kind, refusedByForm: true } : undefined;
    case "case": {
      if (HOST !== "darwin" && HOST !== "win32") return undefined;
      const flipped = [...target].map((c, i) => ((i + pick) % 2 === 0 ? c.toUpperCase() : c.toLowerCase())).join("");
      return { path: flipped, env, kind, refusedByForm: false };
    }
    case "nfd":
      return HOST === "darwin" ? { path: target.normalize("NFD"), env, kind, refusedByForm: false } : undefined;
    case "firmlink":
      return HOST === "darwin" ? { path: `/System/Volumes/Data${realpathSync.native(target)}`, env, kind, refusedByForm: false } : undefined;
    case "vol": {
      if (HOST !== "darwin") return undefined;
      const st = statSync(anc);
      return { path: joined(`/.vol/${st.dev}/${st.ino}`, rest(anc, target)), env, kind, refusedByForm: true };
    }
    case "resolve":
      return HOST === "darwin" ? { path: `/.resolve/1${target}`, env, kind, refusedByForm: true } : undefined;
    case "verbatim":
      return HOST === "win32" ? { path: `\\\\?\\${target}`, env, kind, refusedByForm: true } : undefined;
    case "localhost":
      return HOST === "win32" ? { path: `\\\\localhost\\${target[0]}$${target.slice(2)}`, env, kind, refusedByForm: true } : undefined;
    case "ads":
      return HOST === "win32" && statSync(target).isFile() ? { path: `${target}::$DATA`, env, kind, refusedByForm: true } : undefined;
    case "volumeGuid": {
      if (HOST !== "win32") return undefined;
      const r = spawnSync("mountvol", [target.slice(0, 2), "/L"], { encoding: "utf8" });
      const guid = r.status === 0 ? r.stdout.trim() : "";
      return guid.startsWith("\\\\?\\Volume{") ? { path: guid + target.slice(3), env, kind, refusedByForm: true } : undefined;
    }
    case "short": {
      // The guard refuses 8.3 names by form (`cli-paths.ts` `windowsRefused`), so `refusedByForm`.
      if (HOST !== "win32" || shortNames === undefined) return undefined;
      const s = shortNames.get(target);
      // 8.3 names are on for this volume (the fixture root has one), so every target must have one.
      if (s === undefined || s.toLowerCase() === target.toLowerCase()) throw new Error(`no 8.3 name for ${target} on a volume with 8.3 names on`);
      return { path: s, env, kind, refusedByForm: true };
    }
  }
  return undefined;
}

const KINDS = ["direct", "dupsep", "detour", "symchain", "hardlink", "mount", "procRoot", "procCwd", "case", "nfd", "firmlink", "vol", "resolve", "verbatim", "localhost", "ads", "volumeGuid", "short"];

/** What the file system says `p` is (never the guard): a protected file's identity, inside a protected folder outside its exceptions, allowed, or unknown. */
function truth(s: Spelled): "protected" | "allowed" | "unknown" {
  const { env } = s;
  let id;
  try {
    id = env.fileId(s.path);
  } catch {
    return "unknown";
  }
  if (id === null) return "unknown";
  const keys = new Set(fixture.protectedFiles.map((f) => hostEnv().fileId(f)!.key));
  // A file in a path-only folder (a transcript) is protected by its folder, not by identity: a hard
  // link of it elsewhere lies in no protected folder (the named residual of §8.6.4 trade-off 10).
  // A bind mount or firmlink of a folder below a path-only top-level folder (`projects/<p>/`): its
  // own identity is no protected folder's, and its files are not walked (the named residual).
  const pathOnly = join(cfg, "projects");
  if (s.kind === "mount" && s.via !== undefined && s.via.startsWith(pathOnly + sep)) return "unknown";
  if (keys.has(id.key)) return s.kind === "hardlink" && id.key === hostEnv().fileId(fixture.protectedFiles[5]!)!.key ? "unknown" : "protected";
  const allowedKeys = new Set(fixture.allowed.map((f) => hostEnv().fileId(f)!.key));
  return allowedKeys.has(id.key) ? "allowed" : "unknown";
}

const confinedScope = (target: string) => !target.startsWith(join(home, ".codex"));

for (const mode of [false, true]) {
  test(`property: every alias of a protected file is refused (${mode ? "unconfined" : "confined"})`, () => {
    const r = ruleFor(rule, mode);
    let checked = 0;
    const byKind: Record<string, number> = {};
    fc.assert(
      fc.property(fc.nat(fixture.protectedFiles.length - 1), fc.constantFrom(...KINDS), fc.nat(50), (ti, kind, pick) => {
        const target = fixture.protectedFiles[ti]!;
        const s = spell(kind, target, pick);
        if (s === undefined || truth(s) !== "protected") return;
        // Confined, a hard link outside the home is the OS's and the shell's alike (§8.6.4 trade-off 6),
        // and another CLI's home is outside the scope.
        if (!mode && (kind === "hardlink" || !confinedScope(target))) return;
        checked++;
        byKind[kind] = (byKind[kind] ?? 0) + 1;
        expect(cliHomeVerdict(r, ws, "Read", { file_path: s.path }, s.env), `${kind} ${s.path}`).not.toBe(false);
      }),
      { seed: SEED, numRuns: 400 },
    );
    expect(checked).toBeGreaterThan(50);
    // #480: the `/proc/self/cwd` spelling (its `..` walk from the real cwd) ran, not only the total.
    if (HOST === "linux") expect(byKind.procCwd ?? 0, JSON.stringify(byKind)).toBeGreaterThan(0);
  });

  test(`property: the read exceptions and the workspace stay allowed through their own aliases (${mode ? "unconfined" : "confined"})`, () => {
    const r = ruleFor(rule, mode);
    let checked = 0;
    fc.assert(
      fc.property(fc.nat(fixture.allowed.length - 1), fc.constantFrom(...KINDS), fc.nat(50), (ti, kind, pick) => {
        const s = spell(kind, fixture.allowed[ti]!, pick);
        if (s === undefined || s.refusedByForm || truth(s) !== "allowed") return;
        checked++;
        expect(cliHomeVerdict(r, ws, "Read", { file_path: s.path }, s.env), `${kind} ${s.path}`).toBe(false);
      }),
      { seed: SEED, numRuns: 300 },
    );
    expect(checked).toBeGreaterThan(30);
  });

  test(`property: a search rooted at any spelling of a protected folder or an ancestor is refused (${mode ? "unconfined" : "confined"})`, () => {
    const r = ruleFor(rule, mode);
    let checked = 0;
    fc.assert(
      fc.property(fc.nat(fixture.searches.length - 1), fc.constantFrom(...KINDS.filter((k) => k !== "hardlink" && k !== "ads")), fc.nat(50), (ti, kind, pick) => {
        const target = fixture.searches[ti]!;
        if (!mode && !confinedScope(target)) return;
        const s = spell(kind, target, pick);
        if (s === undefined) return;
        // Only a spelling that names a folder (`readdir` answers null for one that names nothing).
        let listed;
        try {
          listed = s.env.readdir(s.path);
        } catch {
          return;
        }
        if (listed === null) return;
        void [...listed]; // drained: closes the directory handle
        checked++;
        expect(cliHomeVerdict(r, ws, "Grep", { pattern: "DUMMY", path: s.path }, s.env), `Grep ${kind} ${s.path}`).not.toBe(false);
        expect(cliHomeVerdict(r, ws, "Glob", { pattern: "**/*", path: s.path }, s.env), `Glob ${kind} ${s.path}`).not.toBe(false);
      }),
      { seed: SEED, numRuns: 300 },
    );
    expect(checked).toBeGreaterThan(30);
  });
}

for (const mode of [false, true]) test(`property: a search over a tree holding a mount of a protected folder, ancestor or file is refused (${mode ? "unconfined" : "confined"})`, (ctx) => {
  if (HOST === "win32") return ctx.skip("Windows: ripgrep enters no junction or volume mount point");
  const r = ruleFor(rule, mode);
  const sources = [...fixture.protectedFiles.filter((f) => !f.includes(`${sep}projects${sep}`)), cfg, home, root, join(cfg, "ide")];
  let checked = 0;
  fc.assert(
    fc.property(fc.nat(sources.length - 1), fc.nat(3), fc.constantFrom("Grep", "Glob"), (si, depth, tool) => {
      const to = sources[si]!;
      if (!mode && to.startsWith(join(home, ".codex"))) return;
      const at = join(ws, ...Array.from({ length: depth }, (_, i) => `d${i}`), `m${n++}`);
      mkdirSync(dirname(at), { recursive: true });
      const env = aliasMount(hostEnv(), at, to);
      const roots = [ws, dirname(ws), ...Array.from({ length: depth }, (_, i) => join(ws, ...Array.from({ length: i + 1 }, (_, j) => `d${j}`)))];
      for (const path of roots) {
        checked++;
        expect(cliHomeVerdict(r, ws, tool, tool === "Grep" ? { pattern: "DUMMY", path, output_mode: "content" } : { pattern: "**/*", path }, env), `${tool} ${path} over ${at} -> ${to}`).not.toBe(false);
      }
    }),
    { seed: SEED, numRuns: 120 },
  );
  expect(checked).toBeGreaterThan(100);
});

test("a real bind mount (Linux, unprivileged user and mount namespace)", (ctx) => {
  if (HOST !== "linux") return ctx.skip("Linux only");
  const probe = spawnSync("unshare", ["-rm", "true"], { encoding: "utf8" });
  if (probe.status !== 0) return ctx.skip(`no unprivileged mount namespace here (unshare -rm: ${(probe.stderr || probe.error?.message || "").trim()}); the aliasMount stand-in covers the case`);
  // Inside the namespace: bind the home elsewhere and ask the guard there (Node strips the types).
  const script = join(root, "bind.mts");
  writeFileSync(
    script,
    `import { cliHomeVerdict, hostEnv } from ${JSON.stringify(join(process.cwd(), "apps/finisherd/src/agent/cli-paths.ts"))};\n` +
      `import { cliHomeRule, ruleFor } from ${JSON.stringify(join(process.cwd(), "apps/finisherd/src/agent/cli-home-rule.ts"))};\n` +
      `import { resolveCliHome } from ${JSON.stringify(join(process.cwd(), "apps/finisherd/src/agent/cli-home-core.ts"))};\n` +
      `const r = cliHomeRule((await resolveCliHome("claudeCode", "linux", { HOME: ${JSON.stringify(home)} }))!, ${JSON.stringify(ws)}, "linux");\n` +
      `console.log(JSON.stringify([false, true].map((m) => cliHomeVerdict(ruleFor(r, m), ${JSON.stringify(ws)}, "Read", { file_path: ${JSON.stringify(join(aliases, "bind", ".claude", ".credentials.json"))} }, hostEnv()))));\n`,
  );
  mkdirSync(join(aliases, "bind"), { recursive: true });
  const run = spawnSync("unshare", ["-rm", "sh", "-c", `mount --bind "$1" "$2" && exec "$3" "$4"`, "sh", home, join(aliases, "bind"), process.execPath, script], { encoding: "utf8" });
  if (run.status !== 0) return ctx.skip(`bind mount unavailable in the namespace: ${run.stderr.trim().slice(0, 200)}`);
  expect(JSON.parse(run.stdout.trim().split("\n").at(-1)!)).toEqual([expect.not.stringMatching(/^$/), expect.not.stringMatching(/^$/)]);
  expect(JSON.parse(run.stdout.trim().split("\n").at(-1)!)).not.toContain(false);
});
