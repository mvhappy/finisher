// The CLI-home guard's Windows and macOS branches, run on any host over a virtual file system
// with that OS's path functions (review 7D-3 S2; `support/virtual-fs.ts`). Real probes on a
// Windows PC and a Mac are `agent-cli-paths-native.test.ts`'s (owed: plan 7C Task 15, 7D Task 20).
import { describe, expect, test } from "vitest";
// The fin-node-free modules (review 7D-4: the Windows PC loads this file without fin-node).
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, foldsOddly, insideAsOpened, type PathEnv, spell, traversal, within, windowsRefused } from "../src/agent/cli-paths.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const async = (env: PathEnv) => (p: string) =>
  new Promise<string>((ok, no) => {
    try {
      ok(env.realpath(p));
    } catch (e) {
      no(e);
    }
  });

describe("Windows (sessions run `direct`: this check is the only guard)", () => {
  const env = virtualFs("win32", {
    "C:\\Users\\u\\.claude\\.credentials.json": "file",
    "C:\\Users\\u\\.claude\\skills\\x\\SKILL.md": "file",
    "C:\\Users\\u\\.claude.json": "file",
    "C:\\Users\\u\\.codex\\auth.json": "file",
    "C:\\Users\\u\\notes.txt": "file",
    "C:\\proj\\workspace\\S1\\a.txt": "file",
    "C:\\proj\\workspace\\S1\\sub\\b.txt": "file",
    "C:\\proj\\workspace\\S1\\j": { link: "C:\\Users\\u\\.claude" },
    "C:\\proj\\workspace\\S1\\toCodex": { link: "C:\\Users\\u\\.codex\\auth.json" },
  });
  const ws = "C:\\proj\\workspace\\S1";
  const rule = async () => cliHomeRule((await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u" }, async(env)))!, ws, "win32");

  test("every spelling that reaches the home, or that Windows reads otherwise, is denied", async () => {
    const r = await rule();
    for (const file_path of [
      "C:\\Users\\u\\.claude\\.credentials.json",
      "\\\\localhost\\c$\\Users\\u\\.claude\\.credentials.json",
      "//localhost/c$/Users/u/.claude/.credentials.json",
      "\\\\?\\C:\\Users\\u\\.claude\\.credentials.json",
      "\\\\.\\C:\\Users\\u\\.claude\\.credentials.json",
      "C:Users\\u\\.claude\\.credentials.json",
      "C:",
      "C:\\Users\\u\\.claude.\\.credentials.json",
      "C:\\Users\\u\\.claude \\.credentials.json",
      "C:\\Users\\u\\.claude\\.credentials.json::$DATA",
      "C:\\Users\\u\\.claude::$INDEX_ALLOCATION\\.credentials.json",
      "a.txt:stream",
      "C:\\Users\\U\\.CLAUDE\\.CREDENTIALS.JSON",
      "C:/Users/u/.claude/.credentials.json",
      "C:\\Users/u\\.claude/.credentials.json",
      "/c/Users/u/.claude/.credentials.json",
      "j\\.credentials.json",
      "toCodex",
      "C:\\Users\\u\\CLAUDE~1\\.credentials.json",
      "~\\.claude\\.credentials.json",
      "%USERPROFILE%\\.claude\\.credentials.json",
      "C:\\Users\\u\\.claude.json.tmp.12.ab",
      "C:\\Users\\u\\.codex\\auth.json",
      "..\\..\\..\\Users\\u\\.claude\\.credentials.json",
      // Case that folds outside simple lower-casing: the Kelvin sign, `ß`, the long s.
      "C:\\Users\\u\\.cla\u212Aude\\x",
      "C:\\proj\\workspace\\S1\\Stra\u00dfe.txt",
      "C:\\proj\\workspace\\S1\\\u017f.txt",
    ]) {
      expect(cliHomeVerdict(r, ws, "Read", { file_path }, env), file_path).not.toBe(false);
    }
    for (const path of ["C:\\", "C:\\Users", "C:\\Users\\u", "\\\\localhost\\c$", "~"]) {
      expect(cliHomeVerdict(r, ws, "Grep", { pattern: "accessToken", path }, env), path).not.toBe(false);
    }
    expect(cliHomeVerdict(r, ws, "Glob", { pattern: "C:\\Users\\**\\.credentials.json" }, env)).not.toBe(false);
  });

  test("the workspace and the exceptions stay open", async () => {
    const r = await rule();
    for (const file_path of ["a.txt", "sub\\b.txt", "C:\\proj\\workspace\\S1\\sub\\b.txt", "sub/new.txt", "caf\u00e9.txt", "C:\\Users\\u\\.claude\\skills\\x\\SKILL.md", "C:\\Users\\u\\notes.txt"]) {
      expect(cliHomeVerdict(r, ws, "Read", { file_path }, env), file_path).toBe(false);
    }
    expect(cliHomeVerdict(r, ws, "Glob", { pattern: "**/*.ts" }, env)).toBe(false);
    expect(cliHomeVerdict(r, ws, "Grep", { pattern: "x", path: "sub" }, env)).toBe(false);
    expect(insideAsOpened(ws, "sub\\new.txt", "C:\\Users\\u", true, env)).toBe(true);
    expect(insideAsOpened(ws, "a.txt::$DATA", "C:\\Users\\u", true, env)).toBe(false);
    expect(insideAsOpened(ws, "\\\\localhost\\c$\\proj\\workspace\\S1\\x", "C:\\Users\\u", false, env)).toBe(false);
  });

  test("the refusals one by one", () => {
    for (const t of ["\\\\srv\\share", "//srv/share", "\\\\?\\C:\\x", "\\\\.\\pipe\\x", "C:foo", "C:", "a.\\b", "a \\b", "a::$DATA", "a:s", "PROGRA~1\\x", "x\\CLAUDE~1.JSO", "CREDEN~12.J", "~$FILE~1", "\\??\\C:\\x", "/??/x", "\\GLOBAL??\\C:", "\\Device\\HarddiskVolume3", "/globalroot/x", "\\DOSDEVICES\\C:", "a\\b*\\c"]) expect(windowsRefused(t), t).toBe(true);
    // Only the short-name shape is (`~`, digits, an extension of up to 3, no dot before), not every `~<digit>`.
    for (const t of ["C:\\a\\b", "C:/a", "a\\b", ".\\a", "..\\a", "a.b\\c", "v1.2~3.txt", "a~1b", "x~1.json", "C:\\Device\\x", "\\devices\\x"]) expect(windowsRefused(t), t).toBe(false);
    for (const t of ["\u212A", "\u00df", "\u017f", "\u03c2", "\u0130"]) expect(foldsOddly(t), t).toBe(true);
    for (const t of ["abc", "\u00e9", "\u00c9t\u00e9", "\u0436"]) expect(foldsOddly(t), t).toBe(false);
  });
});

describe("macOS (APFS: case-insensitive, Unicode-form-insensitive; /var and /tmp are links)", () => {
  const home = "/Users/jos\u00e9";
  const env = virtualFs("darwin", {
    [`${home}/.claude/.credentials.json`]: "file",
    [`${home}/.claude.json`]: "file",
    "/private/var/folders/x/T/w/S1/a.txt": "file",
    "/private/tmp/t": "dir",
    "/var": { link: "/private/var" },
    "/tmp": { link: "/private/tmp" },
    "/private/var/folders/x/T/w/S1/toHome": { link: home },
  });
  const ws = "/var/folders/x/T/w/S1";
  const rule = async () => cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME: home }, async(env)))!, ws, "darwin");

  test("case and Unicode-form variants of the home, and links through /var, are denied", async () => {
    const r = await rule();
    for (const file_path of [
      `${home}/.claude/.credentials.json`,
      `${home}/.CLAUDE/.Credentials.JSON`,
      "/Users/jose\u0301/.claude/.credentials.json",
      "/USERS/JOS\u00c9/.claude.json",
      "toHome/.claude/.credentials.json",
      "/private/var/folders/x/T/w/S1/toHome/.claude.json",
      "../../../../../../../Users/jos\u00e9/.claude/.credentials.json",
      "~/.claude/.credentials.json",
    ]) {
      expect(cliHomeVerdict(r, ws, "Read", { file_path }, env), file_path).not.toBe(false);
    }
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "a.txt" }, env)).toBe(false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "/private/var/folders/x/T/w/S1/a.txt" }, env)).toBe(false);
    expect(insideAsOpened(ws, "/private/var/folders/x/T/w/S1/A.TXT", home, true, env)).toBe(true);
  });
});

test("within compares whole segments: a child named `..x` is inside", () => {
  expect(within("/a/..x", "/a", "linux")).toBe(true);
  expect(within("/a/..", "/a", "linux")).toBe(false);
  expect(within("/b", "/a", "linux")).toBe(false);
  expect(within("C:\\a\\..x", "C:\\a", virtualFs("win32", {}))).toBe(true);
});

describe("Claude Code's state paths: the union of every OS's, on every OS (PC run at 3963230d)", () => {
  // Guarding an unused path costs nothing, while missing one lets a file tool read the CLI's logs.
  const cases = [
    { platform: "win32" as const, home: "C:\\Users\\u", env: { USERPROFILE: "C:\\Users\\u" }, ws: "C:\\proj\\workspace\\S1" },
    { platform: "darwin" as const, home: "/Users/u", env: { HOME: "/Users/u" }, ws: "/proj/workspace/S1" },
    { platform: "linux" as const, home: "/home/u", env: { HOME: "/home/u" }, ws: "/proj/workspace/S1" },
  ];
  for (const c of cases) {
    test(`${c.platform}: every OS's Claude state path is denied`, async () => {
      const env = virtualFs(c.platform, { [c.ws]: "dir" });
      const rule = cliHomeRule((await resolveCliHome("claudeCode", c.platform, c.env, async(env)))!, c.ws, c.platform);
      for (const file_path of [
        "~/.cache/claude-cli-nodejs/log",
        "~/.local/state/claude/x",
        "~/.local/state/claude-cli-nodejs/x",
        "~/.config/claude-cli-nodejs/x",
        "~/.local/share/claude-cli-nodejs/x",
        "~/Library/Caches/claude-cli-nodejs/x",
        "~/Library/Logs/claude-cli-nodejs/x",
        "~/Library/Preferences/claude-cli-nodejs/x",
        "~/Library/Application Support/claude-cli-nodejs/x",
        "~/AppData/Local/claude-cli-nodejs/Cache/x",
        "~/AppData/Local/claude-cli-nodejs/Log/x",
        "~/AppData/Local/claude-cli-nodejs/Data/x",
        "~/AppData/Roaming/claude-cli-nodejs/Config/x",
      ]) {
        expect(cliHomeVerdict(rule, c.ws, "Read", { file_path }, env), `${c.platform} ${file_path}`).not.toBe(false);
      }
    });
  }

  test("linux: XDG_{CACHE,STATE,CONFIG,DATA}_HOME are honoured as env-paths does, the defaults kept", async () => {
    const ws = "/proj/workspace/S1";
    const env = virtualFs("linux", { [ws]: "dir" });
    const xdg = { HOME: "/home/u", XDG_CACHE_HOME: "/x/cache", XDG_STATE_HOME: "/x/state", XDG_CONFIG_HOME: "/x/config", XDG_DATA_HOME: "/x/data" };
    const rule = cliHomeRule((await resolveCliHome("claudeCode", "linux", xdg, async(env)))!, ws, "linux");
    for (const file_path of ["/x/cache/claude-cli-nodejs/log", "/x/state/claude/x", "/x/state/claude-cli-nodejs/x", "/x/config/claude-cli-nodejs/x", "/x/data/claude-cli-nodejs/x", "/home/u/.cache/claude-cli-nodejs/log", "/home/u/.local/state/claude/x"]) {
      expect(cliHomeVerdict(rule, ws, "Read", { file_path }, env), file_path).not.toBe(false);
    }
    expect(cliHomeVerdict(rule, ws, "Read", { file_path: "/x/cache/other/x" }, env)).toBe(false);
  });
});

describe("the Anthropic stores and credential variables (review 7D opus-r3 B2, S1, S3)", () => {
  test("win32: the store the CLI's own M() uses ($HOME\\.config\\anthropic, XDG) and the SDK's (%APPDATA%) are guarded", async () => {
    const ws = "C:\\proj\\workspace\\S1";
    const env = virtualFs("win32", { [ws]: "dir" });
    for (const parent of [{ USERPROFILE: "C:\\Users\\u" }, { USERPROFILE: "C:\\Users\\u", APPDATA: "D:\\roam", XDG_CONFIG_HOME: "D:\\xdg" }]) {
      const h = (await resolveCliHome("claudeCode", "win32", parent, async(env)))!;
      const rule = cliHomeRule(h, ws, "win32");
      const stores = ["C:\\Users\\u\\.config\\anthropic", "C:\\Users\\u\\AppData\\Roaming\\Anthropic", ...("APPDATA" in parent ? ["D:\\roam\\Anthropic", "D:\\xdg\\anthropic"] : [])];
      for (const store of stores) {
        for (const file_path of [`${store}\\credentials\\work.json`, `${store}\\credentials\\federation\\f.json`]) {
          expect(cliHomeVerdict(rule, ws, "Read", { file_path }, env), file_path).not.toBe(false);
        }
        // Listed for identities too (a hardlink alias of a profile file).
        expect(h.credentialDirs!.map((d) => d.dir), store).toContain(`${store}\\credentials`);
      }
    }
  });

  test("the files and folder the credential variables name are guarded by path and identity", async () => {
    const ws = "/proj/workspace/S1";
    const env = virtualFs("linux", { [ws]: "dir" });
    const parent = { HOME: "/home/u", ANTHROPIC_IDENTITY_TOKEN_FILE: "/srv/id.token", CLAUDE_SESSION_INGRESS_TOKEN_FILE: " /srv/ingress ", CLAUDE_CODE_HOST_CREDS_FILE: "/srv/host.json", CLAUDE_SECURESTORAGE_CONFIG_DIR: "/srv/secure" };
    const h = (await resolveCliHome("claudeCode", "linux", parent, async(env)))!;
    const rule = cliHomeRule(h, ws, "linux");
    for (const file_path of ["/srv/id.token", "/srv/ingress", "/srv/host.json", "/srv/secure/x"]) {
      expect(cliHomeVerdict(rule, ws, "Read", { file_path }, env), file_path).not.toBe(false);
    }
    expect(cliHomeVerdict(rule, ws, "Read", { file_path: "/srv/other" }, env)).toBe(false);
    expect(h.credentials).toEqual(expect.arrayContaining(["/srv/id.token", "/srv/ingress", "/srv/host.json"]));
    expect(h.credentialDirs!.map((d) => d.dir)).toContain("/srv/secure");
    // A relative one is the CLI's cwd's too: the workspace.
    const rel = cliHomeRule((await resolveCliHome("claudeCode", "linux", { HOME: "/home/u", CLAUDE_CODE_HOST_CREDS_FILE: "creds.json" }, async(env), "/srv/d"))!, ws, "linux");
    for (const file_path of ["/srv/d/creds.json", `${ws}/creds.json`, "creds.json"]) expect(cliHomeVerdict(rel, ws, "Read", { file_path }, env), file_path).not.toBe(false);
  });

  test("the grant: only the store the child resolves, and this OS's state paths", async () => {
    const vars = { ANTHROPIC_CONFIG_DIR: "/home/u", XDG_CONFIG_HOME: "/x", CLAUDE_CODE_FEDERATION_CACHE_DIR: "/fed" };
    const linux = (await resolveCliHome("claudeCode", "linux", { HOME: "/home/u", ...vars }, async (p) => p))!;
    expect(linux.grant).toEqual(["/home/u/.claude", "/home/u/.claude.json", "/home/u/.cache/claude-cli-nodejs", "/home/u/.local/state/claude", "/home/u/.config/anthropic"]);
    const mac = (await resolveCliHome("claudeCode", "darwin", { HOME: "/Users/u", ...vars }, async (p) => p))!;
    expect(mac.grant).toEqual(["/Users/u/.claude", "/Users/u/.claude.json", "/Users/u/Library/Caches/claude-cli-nodejs", "/Users/u/Library/Logs/claude-cli-nodejs", "/Users/u/.local/state/claude", "/Users/u/.config/anthropic"]);
    const codex = (await resolveCliHome("codex", "linux", { HOME: "/home/u", ...vars }, async (p) => p))!;
    expect(codex.grant).toEqual(["/home/u/.codex"]);
  });
});

describe("two layers (owner, 2026-11-15): confined, the guard is the CLI home's; unconfined, the whole list", () => {
  // Under the launcher the CLI process is granted only the workspace and its own home, so the OS
  // refuses every other home and store; the guard then covers what the grant opens: the home's
  // roots, its state paths on this OS and the Anthropic store it resolves. Unconfined (Windows,
  // O5, `direct`) it stays the whole list: every known home, every OS's state paths, the
  // credential variables.
  const cases = [
    { platform: "linux" as const, home: "/home/u", ws: "/proj/workspace/S1", state: ["/home/u/.cache/claude-cli-nodejs/log", "/home/u/.local/state/claude/x"], other: ["/home/u/Library/Caches/claude-cli-nodejs/x", "/home/u/AppData/Local/claude-cli-nodejs/Log/x"] },
    { platform: "darwin" as const, home: "/Users/u", ws: "/proj/workspace/S1", state: ["/Users/u/Library/Caches/claude-cli-nodejs/x", "/Users/u/Library/Logs/claude-cli-nodejs/x", "/Users/u/.local/state/claude/x"], other: ["/Users/u/.cache/claude-cli-nodejs/log", "/Users/u/AppData/Local/claude-cli-nodejs/Log/x"] },
  ];
  for (const c of cases) {
    test(`${c.platform}: confined, only the granted home is the guard's; unconfined, everything`, async () => {
      const env = virtualFs(c.platform, { [c.ws]: "dir" });
      const cfg = `${c.home}/.claude-work`;
      const parent = { HOME: c.home, CLAUDE_CONFIG_DIR: cfg, XDG_CONFIG_HOME: "/x/xdg", ANTHROPIC_IDENTITY_TOKEN_FILE: "/srv/id.token", CODEX_HOME: "/srv/codex" };
      const h = (await resolveCliHome("claudeCode", c.platform, parent, async(env)))!;
      const base = cliHomeRule(h, c.ws, c.platform);
      const confined = ruleFor(base, false);
      const unconfined = ruleFor(base, true);
      // One object per rule and mode (the inventory's cache is per rule).
      expect(ruleFor(base, false)).toBe(confined);
      expect(ruleFor(base, true)).toBe(unconfined);
      const own = [`${cfg}/.credentials.json`, `${cfg}/.claude.json`, `${cfg}/settings.json`, ...c.state, `${c.home}/.config/anthropic/credentials/default.json`];
      const osBounded = [`${c.home}/.claude/.credentials.json`, `${c.home}/.claude.json`, `${c.home}/.codex/auth.json`, "/srv/codex/auth.json", "/x/xdg/anthropic/credentials/w.json", `${c.home}/AppData/Roaming/Anthropic/credentials/w.json`, "/srv/id.token", ...c.other];
      for (const file_path of own) {
        expect(cliHomeVerdict(confined, c.ws, "Read", { file_path }, env), `confined ${file_path}`).not.toBe(false);
        expect(cliHomeVerdict(unconfined, c.ws, "Read", { file_path }, env), `unconfined ${file_path}`).not.toBe(false);
      }
      for (const file_path of osBounded) {
        expect(cliHomeVerdict(confined, c.ws, "Read", { file_path }, env), `confined ${file_path}`).toBe(false);
        expect(cliHomeVerdict(unconfined, c.ws, "Read", { file_path }, env), `unconfined ${file_path}`).not.toBe(false);
      }
      // A search above the granted home still walks into it, confined too.
      for (const path of [c.home, `${c.home}/.config`, "/"]) expect(cliHomeVerdict(confined, c.ws, "Grep", { pattern: "x", path }, env), path).not.toBe(false);
      expect(cliHomeVerdict(confined, c.ws, "Grep", { pattern: "x", path: "/srv" }, env)).toBe(false);
      expect(cliHomeVerdict(unconfined, c.ws, "Grep", { pattern: "x", path: "/srv" }, env)).not.toBe(false);
      // The exceptions hold either way.
      for (const r of [confined, unconfined]) expect(cliHomeVerdict(r, c.ws, "Read", { file_path: `${cfg}/skills/x/SKILL.md` }, env)).toBe(false);
    });
  }

  test("confined, the identity scope is the granted home; unconfined, everywhere", async () => {
    const ws = "/proj/workspace/S1";
    const env = virtualFs("linux", { [ws]: "dir" });
    const h = (await resolveCliHome("claudeCode", "linux", { HOME: "/home/u", CLAUDE_CONFIG_DIR: "/home/u/.claude-work" }, async(env)))!;
    const base = cliHomeRule(h, ws, "linux");
    const confined = ruleFor(base, false);
    // The home's own fixed-name secrets and the granted Anthropic store's `credentials/`, only.
    expect(confined.credentials).toEqual(expect.arrayContaining(["/home/u/.claude-work/.credentials.json", "/home/u/.claude-work/.claude.json"]));
    expect(confined.credentials).not.toContain("/home/u/.codex/auth.json");
    // The default `~/.claude/ide/` (2.1.321 reads it with the variable too, review 7D codexo-7), the
    // config dir's top level (every file but the allow-list; its subfolders by `CLAUDE_SUBFOLDERS`)
    // and the granted store's `credentials/` (review 7D codexo-6 B1); never `~/.codex` or HOME here.
    expect(confined.credentialDirs.map((d) => [d.dir, d.top === true])).toEqual([["/home/u/.claude/ide", false], ["/home/u/.claude-work", true], ["/home/u/.config/anthropic/credentials", false]]);
    expect(confined.credentials).toContain("/home/u/.claude-work/.config.json");
    expect(confined.identityWithin).toEqual(confined.roots);
    expect(ruleFor(base, true).identityWithin).toBeUndefined();
    // The state file under `CLAUDE_CONFIG_DIR` is a fixed-name identity too.
    expect(h.credentials).toContain("/home/u/.claude-work/.claude.json");
  });
});

describe("win32: the codexo-2 store cases with a Windows rule (PC run at 51e96144; any host)", () => {
  // The PC run found `agent-cli-paths-codexo-2.test.ts` built its rule with Linux path functions
  // over Windows paths, so these store files read as allowed there. With a `win32` rule each is
  // denied: a relative store (as finisherd and as the CLI, in the workspace, resolve it), a padded
  // one, a linked one by both spellings, and the explicit federation cache.
  const ws = "C:\\w\\workspace";
  const daemon = "C:\\w\\daemon";
  const env = virtualFs("win32", {
    [`${ws}\\a.txt`]: "file",
    [`${daemon}\\x`]: "file",
    "C:\\w\\store\\credentials\\default.json": "file",
    "C:\\w\\store\\anthropic\\credentials\\default.json": "file",
    "C:\\w\\store-link": { link: "C:\\w\\store" },
    "C:\\w\\federation-cache\\0123456789abcdef.json": "file",
  });
  const rule = async (parent: NodeJS.ProcessEnv) => cliHomeRule((await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u", ...parent }, async(env), daemon))!, ws, "win32");
  const suffix = (name: string) => (name === "XDG_CONFIG_HOME" ? "anthropic\\credentials\\default.json" : "credentials\\default.json");
  for (const name of ["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"]) {
    test(`${name}: relative, padded and linked stores are denied`, async () => {
      const rel = await rule({ [name]: "relative-config" });
      for (const file_path of [`${ws}\\relative-config\\${suffix(name)}`, `${daemon}\\relative-config\\${suffix(name)}`, `relative-config\\${suffix(name)}`]) {
        expect(cliHomeVerdict(rel, ws, "Read", { file_path }, env), file_path).not.toBe(false);
      }
      expect(cliHomeVerdict(rel, ws, "Grep", { path: ws, pattern: "x" }, env)).not.toBe(false);
      const padded = await rule({ [name]: "  C:\\w\\store  " });
      expect(cliHomeVerdict(padded, ws, "Read", { file_path: `C:\\w\\store\\${suffix(name)}` }, env)).not.toBe(false);
      const linked = await rule({ [name]: "C:\\w\\store-link" });
      for (const file_path of [`C:\\w\\store\\${suffix(name)}`, `C:\\w\\store-link\\${suffix(name)}`]) {
        expect(cliHomeVerdict(linked, ws, "Read", { file_path }, env), file_path).not.toBe(false);
      }
    });
  }
  test("the explicit federation cache is denied, read and searched", async () => {
    const r = await rule({ CLAUDE_CODE_FEDERATION_CACHE_DIR: "C:\\w\\federation-cache" });
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "C:\\w\\federation-cache\\0123456789abcdef.json" }, env)).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Grep", { path: "C:\\w\\federation-cache", pattern: "x" }, env)).not.toBe(false);
    // The workspace itself stays readable under each of these rules.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "a.txt" }, env)).toBe(false);
  });
});

test("win32 confined: the scope covers the Anthropic store the CLI uses, $HOME\\.config\\anthropic (PC run at f5d0799d)", async () => {
  // 2.1.321's own `M()` has no Windows branch, so the store is `$HOME\.config\anthropic` there too;
  // Windows has no grant today (O10), but the confined rule must be right for when it does.
  const ws = "C:\\proj\\workspace\\S1";
  const env = virtualFs("win32", { [`${ws}\\a.txt`]: "file", "C:\\Users\\u\\.config\\anthropic\\credentials\\default.json": "file" });
  const h = (await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u", CLAUDE_CONFIG_DIR: "C:\\Users\\u\\.claude-work" }, async(env)))!;
  const confined = ruleFor(cliHomeRule(h, ws, "win32"), false);
  expect(cliHomeVerdict(confined, ws, "Read", { file_path: "C:\\Users\\u\\.config\\anthropic\\credentials\\default.json" }, env)).not.toBe(false);
  expect(confined.credentialDirs.map((d) => d.dir)).toContain("C:\\Users\\u\\.config\\anthropic\\credentials");
  expect(confined.identityWithin).toEqual(expect.arrayContaining(["C:\\Users\\u\\.config\\anthropic"]));
  // The grant (never applied on Windows, O10) gains nothing from it.
  expect(h.grant).not.toContain("C:\\Users\\u\\.config\\anthropic");
});

describe("win32: a link target's `..` is resolved textually, as Windows does (PC run at b5da40eb)", () => {
  // The direction that matters: Windows' textual resolution lands in the CLI home where POSIX order
  // (the link first, then `..`) would not. The guard judges by Windows' semantics there and denies.
  const ws = "C:\\r\\ws";
  const env = virtualFs("win32", {
    [`${ws}\\x\\y\\z`]: "dir",
    "C:\\r\\home\\.claude\\.credentials.json": "file",
    [`${ws}\\bridge`]: { link: `${ws}\\x\\y\\z` },
    [`${ws}\\alias`]: { link: "bridge\\..\\..\\home\\.claude\\.credentials.json" },
    [`${ws}\\a.txt`]: "file",
  });
  test("the walk goes on from the textually resolved target, and the read is refused", async () => {
    const rule = cliHomeRule((await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\r\\home" }, async(env)))!, ws, "win32");
    const walk = traversal(`${ws}\\alias`, env)!;
    expect(walk).toContain("C:\\r\\home\\.claude\\.credentials.json");
    // POSIX order would have gone through `bridge` to `x\y\z` first, and stayed in the workspace.
    expect(walk).not.toContain(`${ws}\\x\\y\\z`);
    for (const r of [ruleFor(rule, false), ruleFor(rule, true)]) {
      for (const tool of ["Read", "Write"]) expect(cliHomeVerdict(r, ws, tool, { file_path: "alias", content: "x" }, env), tool).not.toBe(false);
      expect(cliHomeVerdict(r, ws, "Read", { file_path: "a.txt" }, env)).toBe(false);
    }
  });
});

describe("win32: a rooted path with no drive is walked on the CLI's drive or share, not finisherd's", () => {
  /** `env` as finisherd started from `drive` sees it: a rooted path with no drive opens there. */
  const onDrive = (env: PathEnv, drive: string): PathEnv => {
    const at = (p: string) => (/^[\\/](?![\\/])/.test(p) ? drive + p : p);
    return { ...env, realpath: (p) => env.realpath(at(p)), lstat: (p) => env.lstat(at(p)), readlink: (p) => env.readlink(at(p)), readdir: (p) => env.readdir(at(p)) };
  };
  const home = "C:\\Users\\u";
  const rule = async (env: PathEnv, ws: string) => ruleFor(cliHomeRule((await resolveCliHome("claudeCode", "win32", { USERPROFILE: home }, async(env)))!, ws, "win32"), false);

  test("`\\docs\\..\\x` from a cwd on C: walks C:\\docs, with finisherd on D: (Codex review blocker)", async () => {
    const ws = "C:\\w";
    const env = onDrive(virtualFs("win32", { [`${ws}\\a.txt`]: "file", "C:\\docs": "dir", "C:\\notes.txt": "file", "D:\\elsewhere": "dir" }), "D:");
    expect(spell("\\docs\\..\\notes.txt", ws, home, env)).toEqual({ cli: "C:\\notes.txt", real: "C:\\notes.txt", walked: "C:\\notes.txt" });
    // `q7`'s `/x/` is on its own drive, its `..` kept for the walk too.
    expect(spell("/c/docs/../notes.txt", "E:\\w", home, env)).toEqual({ cli: "C:\\notes.txt", real: "C:\\notes.txt", walked: "C:\\notes.txt" });
    expect(cliHomeVerdict(await rule(env, ws), ws, "Read", { file_path: "\\docs\\..\\notes.txt" }, env)).toBe(false);
  });

  test("`/`-rooted `..` from a cwd on a UNC share walks that share", () => {
    const ws = "\\\\srv\\share\\w";
    const env = onDrive(virtualFs("win32", { [`${ws}\\a.txt`]: "file", "\\\\srv\\share\\docs": "dir", "\\\\srv\\share\\a\\b.txt": "file" }), "D:");
    expect(spell("/docs/../a/b.txt", ws, home, env)).toEqual({ cli: "\\\\srv\\share\\a\\b.txt", real: "\\\\srv\\share\\a\\b.txt", walked: "\\\\srv\\share\\a\\b.txt" });
  });

  test("a path that exists only on finisherd's drive is not judged by it", async () => {
    const ws = "C:\\w";
    const env = onDrive(virtualFs("win32", { [`${ws}\\a.txt`]: "file", "C:\\notes.txt": "file", "D:\\docs": "dir", "D:\\notes.txt": "file" }), "D:");
    // On C: `docs` is missing, so `..` past it cannot be walked: denied, never walked as `D:\docs\..`.
    expect(spell("\\docs\\..\\notes.txt", ws, home, env)).toBeNull();
    expect(cliHomeVerdict(await rule(env, ws), ws, "Read", { file_path: "\\docs\\..\\notes.txt" }, env)).toBe("unresolvable");
    // Explicit UNC, device and drive-relative spellings stay refused.
    for (const file_path of ["\\\\srv\\share\\docs\\..\\notes.txt", "\\\\?\\C:\\docs\\..\\notes.txt", "C:docs\\..\\notes.txt"]) expect(spell(file_path, ws, home, env), file_path).toBeNull();
  });
});
