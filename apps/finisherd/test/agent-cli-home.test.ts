// The CLI's own home (plan 7D Task 19, spec §8.6, §7.4): how `finisherd` resolves it from its own
// environment as the plain CLI would (`cliEnv`, `resolveCliHome`), where no grant can be written
// (Windows, owner question O10; `~/.claude.json` off Windows, O5), the `cliHome` permission rule
// (a CLI file tool's path in the home is denied in every mode, textually and resolved, with
// Claude Code's exceptions) and the file-tool backstop (a file tool that completes without an
// approval Finisher answered stops the instance). Every home here is under the test's temp root.
import { linkSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { sandboxAgentDenyEntries, sandboxAgentDenyEntriesAsWrittenForTest, sandboxAgentDenyRead, sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { LineMapper } from "../src/agent/claude/map.ts";
import { claudePermissions } from "../src/agent/claude/permissions.ts";
import { type CliLine, decodeLine } from "../src/agent/claude/protocol.ts";
import { cliEnv, cliHomeHarness, cliHomeRule, encodeProjectPath, resolveCliHome } from "../src/agent/cli-home.ts";
import { chooseCliHome, withCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeParent } from "../src/agent/cli-home-choice.ts";
import { cliHomeDenied, cliResolve, homeLike, kernelPath } from "../src/agent/cli-paths.ts";
import { unconfinedGuard } from "../src/agent/cli-unconfined.ts";
import { CLI_HOME_RULE, providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { openSessionSandbox, type SessionSandboxDeps, unconfinedOf } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";

const WIN = process.platform === "win32";
/** This host's platform: the guard's path functions and the real file system agree (PC run at 3963230d). */
const HOST = process.platform;
/** finisherd's home variable on this host. */
const homeVar = (home: string): NodeJS.ProcessEnv => (WIN ? { USERPROFILE: home } : { HOME: home });
/** A directory link: a junction on Windows, which needs no privilege. */
const dirLink = (target: string, at: string) => symlinkSync(target, at, WIN ? "junction" : "dir");
/** A file link, or false where this host may not make one (Windows without the symlink privilege). */
const fileLink = (target: string, at: string): boolean => {
  try {
    symlinkSync(target, at, "file");
    return true;
  } catch (e) {
    if (WIN && (e as NodeJS.ErrnoException).code === "EPERM") return false;
    throw e;
  }
};
/** The Claude state paths the grant names on this host (`resolveCliHome`'s `stateAt`). */
const grantState = (home: string) =>
  WIN ? [] : HOST === "darwin" ? [join(home, "Library", "Caches", "claude-cli-nodejs"), join(home, "Library", "Logs", "claude-cli-nodejs"), join(home, ".local", "state", "claude")] : [join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude")];
/** The Anthropic store the grant names on this host (none on Windows, O10). */
const grantAnthropic = (home: string) => (WIN ? [] : [join(home, ".config", "anthropic")]);
let tmp: string;
beforeEach(() => {
  // `.native`, as `resolveCliHome`'s `realpath` (a Windows temp folder may be an 8.3 name).
  tmp = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-cli-home-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

describe("which home, and how it is resolved (spec §8.6.1)", () => {
  test("cli_env_resolves_home_like_plain_cli", async () => {
    const parent = { HOME: "/home/u", SHELL: "/usr/bin/zsh", PATH: "/usr/bin", CODEX_HOME: "/srv/codex" };
    // The CLI process: `finisherd`'s `HOME` and `SHELL`; the home variable only when it has one.
    expect(cliEnv("claudeCode", "linux", parent)).toEqual({ HOME: "/home/u", SHELL: "/usr/bin/zsh" });
    expect(cliEnv("claudeCode", "linux", { ...parent, CLAUDE_CONFIG_DIR: "/srv/claude" })).toEqual({ HOME: "/home/u", SHELL: "/usr/bin/zsh", CLAUDE_CONFIG_DIR: "/srv/claude" });
    expect(cliEnv("codex", "linux", parent)).toEqual({ HOME: "/home/u", SHELL: "/usr/bin/zsh", CODEX_HOME: "/srv/codex" });
    expect(cliEnv("codex", "darwin", { HOME: "/Users/u" })).toEqual({ HOME: "/Users/u" });
    // Windows: `USERPROFILE` too, no `SHELL`.
    expect(cliEnv("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u", SHELL: "x" })).toEqual({ HOME: "C:\\Users\\u", USERPROFILE: "C:\\Users\\u" });
    // An empty variable is unset, as for the CLI.
    expect(cliEnv("claudeCode", "linux", { ...parent, CLAUDE_CONFIG_DIR: "" })).not.toHaveProperty("CLAUDE_CONFIG_DIR");

    // The home itself: `~/.claude` with `~/.claude.json`, or the variable's directory alone. On
    // this host's own platform, so its paths join as the real file system does (PC run at 3963230d).
    const home = join(tmp, "u");
    mkdirSync(join(home, ".claude"), { recursive: true });
    const plain = await resolveCliHome("claudeCode", HOST, homeVar(home));
    expect(plain).toMatchObject({ dir: join(home, ".claude"), roots: [join(home, ".claude"), join(home, ".claude.json")], unconfinable: WIN ? "O10" : "O5" });
    // The grant: the roots, this OS's state paths and the Anthropic store the child resolves
    // (owner 2026-11-15, review 7D opus-r3 S1, nit 8).
    expect(plain!.grant).toEqual([join(home, ".claude"), join(home, ".claude.json"), ...grantState(home), ...grantAnthropic(home)]);
    // What the variables name is never granted: the child never sees them (review 7D opus-r3 S1).
    const odd = await resolveCliHome("claudeCode", HOST, { ...homeVar(home), ANTHROPIC_CONFIG_DIR: home, XDG_CONFIG_HOME: join(tmp, "xdg"), CLAUDE_CODE_FEDERATION_CACHE_DIR: join(tmp, "fed") });
    expect(odd!.grant).toEqual(plain!.grant);
    const cfg = join(tmp, "cfg");
    mkdirSync(cfg);
    const moved = await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg });
    expect(moved).toMatchObject({ dir: cfg, roots: [cfg] });
    expect(moved!.unconfinable).toBe(WIN ? "O10" : undefined);
    // Resolved once (a link to the home resolves to it); a missing one stays as written.
    const link = join(tmp, "link");
    dirLink(cfg, link);
    expect((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: link }))!.real).toEqual([cfg]);
    expect((await resolveCliHome("codex", HOST, homeVar(join(tmp, "nobody"))))!.real).toEqual([join(tmp, "nobody", ".codex")]);
    expect((await resolveCliHome("codex", HOST, { ...homeVar(home), CODEX_HOME: cfg }))!.roots).toEqual([cfg]);
    // A `HOME` reached through a link (Fedora Silverblue's `/home -> var/home`): the grant names
    // only resolved paths, the state paths and a missing root by their nearest existing ancestor
    // (Landlock refuses a path through a link; review 7D-1 S6).
    const realHome = join(tmp, "var", "home", "u");
    mkdirSync(join(realHome, ".cache"), { recursive: true });
    mkdirSync(join(realHome, "cfg"));
    dirLink(join(tmp, "var", "home"), join(tmp, "linked"));
    const viaLink = (await resolveCliHome("claudeCode", HOST, { ...homeVar(join(tmp, "linked", "u")), CLAUDE_CONFIG_DIR: join(tmp, "linked", "u", "cfg") }))!;
    expect(viaLink.grant).toEqual([join(realHome, "cfg"), ...grantState(realHome), ...grantAnthropic(realHome)]);
    const plainLinked = (await resolveCliHome("claudeCode", HOST, homeVar(join(tmp, "linked", "u"))))!;
    expect(plainLinked.real).toEqual([join(realHome, ".claude"), join(realHome, ".claude.json")]);
    // Windows: never granted until O10, for both CLIs.
    expect((await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u", CLAUDE_CONFIG_DIR: "C:\\cfg" }, async (p) => p))!.unconfinable).toBe("O10");
    expect((await resolveCliHome("codex", "win32", { USERPROFILE: "C:\\Users\\u" }, async (p) => p))!.unconfinable).toBe("O10");
    // The built-in agent has no home; the fake one only in a test-hooks build with `FIN_FAKE_HOME`.
    expect(await resolveCliHome("builtin", HOST, homeVar(home))).toBeUndefined();
    expect(cliHomeHarness("fake", { FIN_FAKE_HOME: cfg }, false)).toBe(false);
    expect(cliHomeHarness("fake", { FIN_FAKE_HOME: cfg }, true)).toBe(true);
    expect(cliHomeHarness("fake", {}, true)).toBe(false);
  });

  test("windows_has_no_cli_home_grant", async () => {
    // Owner question O10 (spec §8.6.3): on Windows the grant would have the ACL broker rewrite
    // the DACL of every object in the home. Stubbed Windows, the profile enforced: the sandbox
    // opens `direct` with the warning, and the broker is handed no grant at all (so none under
    // the home); the policy refuses a Windows input with `cliHome` (Rust:
    // `nothing_else_of_server_data_or_home_is_granted`, `cli_home_inputs_are_checked`).
    const grants: unknown[] = [];
    const data = join(tmp, "data");
    const project = join(tmp, "P");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    mkdirSync(project, { recursive: true });
    mkdirSync(join(tmp, "hosts"));
    const enforced = (): SandboxStatus => ({ ...sandboxStatus(), os: "windows", agent: { kind: "enforced", detail: "stub" } });
    for (const harness of ["claudeCode", "codex"] as const) {
      const deps: SessionSandboxDeps = {
        serverData: data,
        projectDirOf: () => project,
        finPath: "/bin/sh",
        localEndpoint: "\\\\.\\pipe\\finisher-test",
        status: enforced,
        platform: "win32",
        parent: { USERPROFILE: join(tmp, "winhome"), Path: "C:\\Windows" },
        acl: { active: true, grant: async (g) => void grants.push(g), revoke: async () => 0, sweep: async () => 0 },
        agentGrants: (input) => (grants.push(input), []),
        // The stubbed Windows's list as written (the runtime call takes this host's OS only).
        agentDenyEntries: sandboxAgentDenyEntriesAsWrittenForTest!,
        allowPipe: () => undefined,
        containerSid: () => "S-1-15-2-1",
        hostRoot: join(tmp, "hosts"),
      };
      const s = { id: "01S0000000000000000000000A", projectId: "P1", harness, mode: "draft" } as unknown as Session;
      const scope = await Effect.runPromise(Scope.make());
      try {
        const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(s, harness, deps)));
        // The whole session runs `direct` (no grant to the broker); the status stays the
        // mechanism's and the warning names why (review 7D-1 nit: not `profileNotReady`).
        expect(box.mode, harness).toBe("direct");
        expect(box.status.kind).toBe("enforced");
        expect(unconfinedOf(box)).toBe(true);
        expect(box.warning).toMatchObject({ code: "SANDBOX_DISABLED", details: { reason: "cliHomeNotGranted", cliHome: "notGranted", question: "O10" } });
        // The rule still applies: Finisher's permission checks are what stands there.
        expect(box.cliHome?.roots.length).toBeGreaterThan(0);
      } finally {
        await Effect.runPromise(Scope.close(scope, Exit.void));
      }
    }
    expect(grants).toEqual([]);
  });

  test("windows_never_grants_a_package_manifest", async () => {
    // Codex review of 3bd3cfb15: Windows' ACL broker grants by name, inherited by a folder's
    // subtree, so a folder or junction swapped in at the manifest's path after the check would be
    // granted. A confined Windows process given one is refused before any grant or start.
    const grants: unknown[] = [];
    const data = join(tmp, "data");
    const project = join(tmp, "P");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    mkdirSync(project, { recursive: true });
    mkdirSync(join(tmp, "hosts"));
    const manifest = join(tmp, "codex-package.json");
    writeFileSync(manifest, '{"version":"0.167.0"}');
    const deps: SessionSandboxDeps = {
      serverData: data,
      projectDirOf: () => project,
      finPath: process.execPath,
      localEndpoint: "\\\\.\\pipe\\finisher-test",
      status: (): SandboxStatus => ({ ...sandboxStatus(), os: "windows", agent: { kind: "enforced", detail: "stub" } }),
      platform: "win32",
      parent: { USERPROFILE: join(tmp, "winhome"), Path: "C:\\Windows" },
      acl: { active: true, grant: async (g) => void grants.push(g), revoke: async () => 0, sweep: async () => 0 },
      agentGrants: (input, extra) => (grants.push({ input, extra }), []),
      allowPipe: () => undefined,
      containerSid: () => "S-1-15-2-1",
      hostRoot: join(tmp, "hosts"),
    };
    const s = { id: "01S0000000000000000000000B", projectId: "P1", harness: "fake", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(s, "fake", deps)));
      expect(box.mode).toBe("launcher");
      const before = grants.length;
      const e = await Effect.runPromise(Effect.flip(box.spawn(["C:\\codex\\bin\\codex.exe"], { cwd: box.workspace, stdio: "pipe", packageManifest: manifest })));
      expect(e).toMatchObject({ code: "SANDBOX_UNAVAILABLE", details: { os: "windows" } });
      expect(grants.length).toBe(before);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

describe("the cliHome rule (spec §7.4)", () => {
  const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
  const allowAll: Rule = { id: "r1", effect: "allow", command: "tool:*", layer: "local", source: "test", createdAt: 0 };
  const session = (mode: Session["mode"]) => ({ id: "S1", projectId: "P1", mode, role: "editor", provider: "claudeCode" }) as unknown as Session;

  async function world() {
    const home = join(tmp, "home", ".claude");
    const project = join(tmp, "P");
    const ws = join(project, "workspace", "S1");
    mkdirSync(join(home, "skills", "x"), { recursive: true });
    mkdirSync(join(home, "projects", encodeProjectPath(ws)), { recursive: true });
    mkdirSync(join(home, "projects", encodeProjectPath(join(project, "workspace", "S2"))), { recursive: true });
    mkdirSync(ws, { recursive: true });
    writeFileSync(join(home, ".credentials.json"), "{}");
    dirLink(home, join(ws, "into-home"));
    // A link inside the home that leads out of it: its text is in the home, its target not.
    mkdirSync(join(tmp, "elsewhere"));
    dirLink(join(tmp, "elsewhere"), join(home, "out"));
    // A workspace link to the token (a file link: Windows needs the privilege for it), and one
    // whose `..` the kernel and the CLI read differently.
    const evil = fileLink(join(home, ".credentials.json"), join(ws, "evil"));
    mkdirSync(join(ws, "a", "b"), { recursive: true });
    dirLink(join(ws, "a", "b"), join(ws, "d"));
    const h = (await resolveCliHome("claudeCode", HOST, homeVar(join(tmp, "home"))))!;
    const rule = cliHomeRule(h, ws, HOST);
    const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => project, platform: HOST });
    const decide = (mode: Session["mode"], tool: string, input: unknown, unconfined = false) =>
      Effect.runPromise(perms.explain(session(mode), { tool, input, cliHome: rule, ...(unconfined ? { unconfined } : {}) }));
    return { home, ws, project, rule, decide, evil };
  }

  test("cli_home_paths_denied_every_mode", async () => {
    const { home, ws, project, decide, evil } = await world();
    // The managed rule `cliHome`, or one of its finer names (`cliHome.unresolvable`, `.linkOut`).
    const denied = { decision: "deny", reason: "cliHome", rule: expect.stringMatching(new RegExp(`^${CLI_HOME_RULE}(\\.|$)`)), layer: "managed" };
    for (const mode of ["plan", "draft", "auto"] as const) {
      for (const unconfined of [false, true]) {
        // Directly, by the text, and through a link in the workspace, by the resolved target;
        // an allow-everything rule does not lift it.
        for (const [tool, input] of [
          ["Read", { file_path: join(home, ".credentials.json") }],
          ["Read", { file_path: "into-home/.credentials.json" }],
          ["Edit", { file_path: join(home, "settings.json"), old_string: "a", new_string: "b" }],
          ["Write", { file_path: "into-home/settings.json", content: "{}" }],
          ["Write", { file_path: join(tmp, "home", ".claude.json"), content: "{}" }],
          ["NotebookEdit", { notebook_path: join(home, "n.ipynb") }],
          ["Glob", { pattern: `${home}/**` }],
          ["Grep", { pattern: "token", path: home }],
          ["Write", { file_path: join(home, "skills", "x", "SKILL.md"), content: "x" }],
          ["Read", { file_path: join(home, "projects", encodeProjectPath(join(project, "workspace", "S2")), "t.jsonl") }],
          ["Read", { file_path: `${join(ws, "..", "..", "..", "home", ".claude")}/.credentials.json` }],
          // Denied by the text before any resolution (its target lies outside the home).
          ["Write", { file_path: join(home, "out", "planted.json"), content: "{}" }],
          // `~` as 2.1.321 expands it: against the CLI process's `HOME` (review B1).
          ["Read", { file_path: "~/.claude/.credentials.json" }],
          ["Read", { file_path: "~/.claude.json" }],
          ["Glob", { pattern: "*", path: "~/.claude" }],
          ["Grep", { pattern: "token", path: "~/.claude" }],
          ["Glob", { pattern: "~/.claude/**" }],
          // A relative Glob pattern climbing out of the workspace (or of its `path`).
          ["Glob", { pattern: "../../../home/.claude/**" }],
          ["Glob", { pattern: "../.claude/*.json", path: join(tmp, "home", "x") }],
          // This session's own `projects/` folder is read-only but for `memory/` (review S3): its
          // transcript is what `--resume` loads.
          ["Write", { file_path: join(home, "projects", encodeProjectPath(ws), "0f0e.jsonl"), content: "{}" }],
          ["Edit", { file_path: join(home, "projects", encodeProjectPath(ws), "0f0e.jsonl"), old_string: "a", new_string: "b" }],
          // A search rooted above the home (review 7D-2 K1): `rg --hidden` reads the token.
          ["Grep", { pattern: "accessToken", path: "~", output_mode: "content" }],
          ["Grep", { pattern: "accessToken", path: "/" }],
          ["Grep", { pattern: "accessToken", path: "../../../.." }],
          ["Grep", { pattern: "accessToken", path: join(tmp, "home"), glob: ".claude/.credentials.json" }],
          ["Glob", { path: "~", pattern: ".c*/.cred*" }],
          ["Glob", { pattern: "/**/.credentials.json" }],
          // Spelled as 2.1.321 opens it (review 7D-2 K2): trimmed, past 4096 characters, `..`
          // taken textually after a link.
          ["Read", { file_path: " ~/.claude/.credentials.json" }],
          ["Read", { file_path: `  ${home}/.credentials.json` }],
          ["Read", { file_path: `${join(tmp, "home", ".claude.json")} ` }],
          ["Read", { file_path: `${" ".repeat(4100)}${home}/.credentials.json` }],
          ["Read", { file_path: "evil" }],
          ["Read", { file_path: `${"./".repeat(2100)}evil` }],
          ["Read", { file_path: "d/../evil" }],
          ["Grep", { pattern: "x", path: " ~/.claude" }],
        ] as const) {
          // Spellings through the workspace's file link need it on this host (module helpers).
          if (!evil && JSON.stringify(input).includes("evil")) continue;
          expect(await decide(mode, tool, input, unconfined), `${mode} ${tool} ${JSON.stringify(input)}`).toMatchObject(denied);
        }
        // The exceptions: reads of the user's skills and plugins, reads and writes of this
        // session's own `projects/<encoded workspace>/` (saved tool results, auto memory).
        for (const [tool, input] of [
          ["Read", { file_path: join(home, "skills", "x", "SKILL.md") }],
          // A plugin's own folder; `plugins/` as a whole holds `plugins/data/` (review 7D-4: denied).
          ["Glob", { pattern: `${home}/plugins/cache/**` }],
          ["Read", { file_path: join(home, "projects", encodeProjectPath(ws), "tool-results", "x") }],
        ] as const) {
          expect((await decide(mode, tool, input, unconfined)).reason, `${mode} ${tool}`).not.toBe("cliHome");
        }
        if (mode !== "plan" && !unconfined) {
          expect((await decide(mode, "Write", { file_path: join(home, "projects", encodeProjectPath(ws), "memory", "MEMORY.md"), content: "x" })).decision).toBe("allow");
        }
      }
    }
    // `~` with no CLI home known is outside the workspace for the write checks (plan mode,
    // unconfined): it names the CLI process's home, never a folder `~` in the workspace.
    const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => project, platform: HOST });
    for (const file_path of ["~/notes.md", "~", "~/../x"]) {
      expect((await Effect.runPromise(perms.explain(session("plan"), { tool: "Write", input: { file_path, content: "x" } }))).decision, file_path).toBe("deny");
      expect((await Effect.runPromise(perms.explain(session("draft"), { tool: "Write", input: { file_path, content: "x" }, unconfined: true }))).decision, file_path).toBe("deny");
    }
    // Only the CLI process unconfined (O5, review 7D-1 S1): its file tools' writes are held to the
    // workspace as Q3a holds them; a shell that is the CLI's own child (`nativeShell`, the runtime
    // sets it for Claude Code's `Bash` since 7D Task 20, AM-7) is unconfined with it and asks.
    const cliOnly = (tool: string, input: unknown, nativeShell?: true) => Effect.runPromise(perms.explain(session("draft"), { tool, input, unconfined: "cli", ...(nativeShell === undefined ? {} : { nativeShell }) }));
    expect(await cliOnly("Write", { file_path: join(tmp, "elsewhere", "x"), content: "x" })).toMatchObject({ decision: "deny", reason: "unconfined" });
    expect(await cliOnly("Bash", { command: "ls" }, true)).toMatchObject({ decision: "ask", reason: "unconfined" });
    expect(await Effect.runPromise(perms.explain(session("draft"), { tool: "Bash", input: { command: "ls" }, unconfined: true }))).toMatchObject({ decision: "ask", reason: "unconfined" });
    // The brokered shell's name is gone (7D Task 20): it is no shell any more.
    expect(await Effect.runPromise(perms.explain(session("draft"), { tool: "mcp__finisher__shell", input: { command: "ls" }, unconfined: true }))).toMatchObject({ decision: "allow" });
    // A folder named `~` written as `./~` is the workspace's.
    expect((await decide("plan", "Write", { file_path: "./~/notes.md", content: "x" })).decision).toBe("allow");
    // The CLI's home known, `~` is expanded in the write check too (review 7D-2 nit): outside.
    expect((await decide("plan", "Write", { file_path: "~/notes.md", content: "x" })).decision).toBe("deny");
    // The write checks take the path as the CLI opens it: trimmed, then held to the workspace.
    expect((await decide("plan", "Write", { file_path: " /etc/x", content: "x" })).decision).toBe("deny");
    expect((await decide("draft", "Write", { file_path: " /etc/x", content: "x" }, true)).decision).toBe("deny");
    expect((await decide("plan", "Write", { file_path: "  notes.md ", content: "x" })).decision).toBe("allow");
    // Searches of the workspace stay allowed.
    expect((await decide("draft", "Grep", { pattern: "x", path: "." })).decision).toBe("allow");
    expect((await decide("draft", "Glob", { pattern: "**/*.ts" })).decision).toBe("allow");
    // A file tool outside the home is not this rule's; neither is a tool that is not a file tool.
    expect((await decide("draft", "Read", { file_path: join(ws, "a.txt") })).decision).toBe("allow");
    // WebFetch: 2.1.321 refuses a host without a dot, so `file:` reads nothing; denied here all
    // the same (review 7D-3), any scheme but http and https. An https URL is not this rule's.
    expect(await decide("draft", "WebFetch", { url: `file://${home}/.credentials.json` })).toMatchObject({ decision: "deny", rule: "cliHome.scheme" });
    expect((await decide("draft", "WebFetch", { url: "https://example.com/x" })).reason).not.toBe("cliHome");
    // A path past PATH_MAX is denied outright, never resolved component by component (a 1 MiB
    // input would take minutes of `lstat`s): fast, and fail closed (owner decision 2026-11-15).
    const t0 = Date.now();
    expect(await decide("draft", "Read", { file_path: "a/".repeat(300_000) })).toMatchObject({ decision: "deny", reason: "cliHome" });
    expect(await decide("draft", "Read", { file_path: `${home}/${"a/".repeat(300_000)}` })).toMatchObject({ decision: "deny", reason: "cliHome" });
    expect(Date.now() - t0).toBeLessThan(5_000);
    // An unresolvable target (a dangling link) is denied, failing closed.
    dirLink(join(tmp, "nowhere", "x"), join(ws, "dangling"));
    expect(await decide("draft", "Read", { file_path: "dangling/y" })).toMatchObject({ decision: "deny", reason: "cliHome" });
  });

  test("every_known_cli_home_guarded_whatever_the_harness", async () => {
    // Review 7D-3 S1: a Claude Code session read `~/.codex/auth.json`, the state paths and the
    // CLI's `.claude.json` staging file; a Codex session `~/.claude`. Every session's rule covers
    // every known CLI home (and one a variable names), its state paths and `.claude.json*`.
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(ws, { recursive: true });
    for (const d of [".claude", ".codex", ".cache/claude-cli-nodejs", ".local/state/claude"]) mkdirSync(join(home, d), { recursive: true });
    const cfg = join(tmp, "cfg-claude");
    const cdx = join(tmp, "cfg-codex");
    for (const [harness, parent] of [
      ["claudeCode", { ...homeVar(home), CODEX_HOME: cdx }],
      ["codex", { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg }],
    ] as const) {
      const rule = cliHomeRule((await resolveCliHome(harness, HOST, parent))!, ws, HOST);
      for (const file_path of [
        join(home, ".codex", "auth.json"),
        "~/.codex/auth.json",
        join(home, ".claude", ".credentials.json"),
        join(home, ".claude.json"),
        join(home, ".claude.json.tmp.4242.9f3a"),
        join(home, ".cache", "claude-cli-nodejs", "x"),
        join(home, ".local", "state", "claude", "x"),
        join(harness === "claudeCode" ? cdx : cfg, "auth.json"),
      ]) {
        expect(cliHomeDenied(rule, ws, "Read", { file_path }, HOST), `${harness} ${file_path}`).toBe(true);
      }
      // Not a CLI home: the rest of `HOME` is the sandbox's to bound, and a near name is not `.claude.json`.
      expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, "notes.txt") }, HOST)).toBe(false);
      expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, ".claude.jso") }, HOST)).toBe(false);
    }
  });

  test("anthropic_console_store_and_state_paths_guarded (review 7D opt2 B1, S5; opus-r3 B2; PC run at 3963230d)", async () => {
    // 2.1.321's second sign-in store `M()`: `ANTHROPIC_CONFIG_DIR`, else `$XDG_CONFIG_HOME/anthropic`,
    // else `$HOME/.config/anthropic` on every OS (no Windows branch), and the SDK's `%APPDATA%\Anthropic`;
    // Claude Code's state paths as the union of every OS's. All guarded on every host.
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(ws, { recursive: true });
    let rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
    for (const file_path of [
      join(home, ".config", "anthropic", "credentials", "work.json"),
      join(home, ".config", "anthropic", "credentials", "federation"),
      join(home, "AppData", "Roaming", "Anthropic", "credentials", "work.json"),
      join(home, ".cache", "claude-cli-nodejs", "x"),
      join(home, "Library", "Caches", "claude-cli-nodejs", "x"),
      join(home, "Library", "Logs", "claude-cli-nodejs", "x"),
      join(home, "AppData", "Local", "claude-cli-nodejs", "Log", "x"),
    ]) {
      expect(cliHomeDenied(rule, ws, "Read", { file_path }, HOST), file_path).toBe(true);
    }
    // `$XDG_CONFIG_HOME`, `%APPDATA%` and `ANTHROPIC_CONFIG_DIR` add theirs; the defaults stay.
    const xdg = join(tmp, "xdg");
    const appData = join(tmp, "roaming");
    const anthropic = join(tmp, "anthropic-dir");
    rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), XDG_CONFIG_HOME: xdg, APPDATA: appData, ANTHROPIC_CONFIG_DIR: anthropic }))!, ws, HOST);
    for (const file_path of [join(xdg, "anthropic", "credentials", "x.json"), join(appData, "Anthropic", "credentials", "x.json"), join(anthropic, "credentials", "x.json"), join(home, ".config", "anthropic", "credentials", "x.json"), join(home, "AppData", "Roaming", "Anthropic", "x")]) {
      expect(cliHomeDenied(rule, ws, "Read", { file_path }, HOST), file_path).toBe(true);
    }
    // Windows spelled out (the platform-stub file judges them): every store the CLI or the SDK uses.
    const local = "C:\\Users\\u\\AppData\\Local";
    const winHome = (await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\u", LOCALAPPDATA: local, APPDATA: "D:\\roam" }, async (p) => p))!;
    for (const g of [`${local}\\claude-cli-nodejs\\Config`, "D:\\roam\\Anthropic", "C:\\Users\\u\\AppData\\Roaming\\Anthropic", "C:\\Users\\u\\.config\\anthropic", "C:\\Users\\u\\.cache\\claude-cli-nodejs"]) {
      expect(winHome.guarded, g).toContain(g);
    }
  });

  test("glob_without_a_wildcard_searches_its_parent (review 7D opt2 S1)", async () => {
    // 2.1.321's `xar` with no wildcard searches `dirname(pattern)` with the basename as a
    // slash-free glob that matches at any depth, so a bare absolute pattern lists the home.
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(join(home, ".claude"), { recursive: true });
    mkdirSync(ws, { recursive: true });
    const rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
    for (const pattern of [join(home, ".credentials.json"), `${home}/.claude/.credentials.json`, "/auth.json", join(home, ".codex", "auth.json")]) {
      expect(cliHomeDenied(rule, ws, "Glob", { pattern }, HOST), pattern).toBe(true);
    }
    // A wildcard-free pattern inside the workspace still searches the workspace, allowed.
    expect(cliHomeDenied(rule, ws, "Glob", { pattern: "notes.txt" }, HOST)).toBe(false);
  });

  test("hardlink_alias_to_a_credential_is_denied (review 7D codex-o S1)", async () => {
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    const cred = join(home, ".claude", ".credentials.json");
    mkdirSync(join(home, ".claude", "skills", "x"), { recursive: true });
    mkdirSync(join(ws, "sub"), { recursive: true });
    writeFileSync(cred, "{}");
    const rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
    // No alias yet: an ordinary workspace file is allowed, and the credential has nlink 1.
    writeFileSync(join(ws, "invoice.txt"), "x");
    expect(cliHomeDenied(rule, ws, "Read", { file_path: "invoice.txt" }, HOST)).toBe(false);
    // Hardlink the credential into the workspace, and into a read exception (a skill file).
    rmSync(join(ws, "invoice.txt"));
    linkSync(cred, join(ws, "invoice.txt"));
    linkSync(cred, join(ws, "sub", "deep.txt"));
    linkSync(cred, join(home, ".claude", "skills", "x", "SKILL.md"));
    expect(statSync(join(ws, "invoice.txt")).ino).toBe(statSync(cred).ino);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: "invoice.txt" }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, ".claude", "skills", "x", "SKILL.md") }, HOST)).toBe(true);
    // A search whose folder holds the alias, at any depth, is denied.
    expect(cliHomeDenied(rule, ws, "Grep", { pattern: "accessToken", output_mode: "content" }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Glob", { pattern: "**/*.txt" }, HOST)).toBe(true);
    // An ordinary workspace file with nlink 1 stays allowed.
    writeFileSync(join(ws, "plain.txt"), "x");
    expect(cliHomeDenied(rule, ws, "Read", { file_path: "plain.txt" }, HOST)).toBe(false);
  });

  test("relative_home_variables: the session's own refuses the start, another CLI's is guarded both ways", async () => {
    // Review 7D-4: a relative `CLAUDE_CONFIG_DIR`/`CODEX_HOME` is the CLI's cwd's (the workspace,
    // which the agent writes) to the CLI, and `finisherd`'s cwd's to `finisherd`.
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(ws, { recursive: true });
    await expect(resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: "cfg" })).rejects.toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "relativeHome", name: "CLAUDE_CONFIG_DIR" } });
    await expect(resolveCliHome("codex", HOST, { ...homeVar(home), CODEX_HOME: "./cdx" })).rejects.toMatchObject({ details: { reason: "relativeHome" } });
    const h = (await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CODEX_HOME: "cdx" }, undefined, join(tmp, "server-cwd")))!;
    const rule = cliHomeRule(h, ws, HOST);
    for (const file_path of [join(ws, "cdx", "auth.json"), join("cdx", "auth.json"), join(tmp, "server-cwd", "cdx", "auth.json")]) {
      expect(cliHomeDenied(rule, ws, "Read", { file_path }, HOST), file_path).toBe(true);
    }
  });

  test("plugin_data_is_not_read: the plugins/ exception leaves out each plugin's persistent data", async () => {
    // Review 7D-4: `${CLAUDE_PLUGIN_DATA}` is `~/.claude/plugins/data/{id}/` (2.1.321), which may
    // hold a plugin's secrets; the plugins themselves stay readable.
    const home = join(tmp, "u");
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(join(home, ".claude", "plugins", "data", "p"), { recursive: true });
    mkdirSync(join(home, ".claude", "plugins", "marketplaces", "acme", ".git"), { recursive: true });
    writeFileSync(join(home, ".claude", "plugins", "marketplaces", "acme", ".git", "config"), "x");
    mkdirSync(ws, { recursive: true });
    const rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, ".claude", "plugins", "data", "p", "token") }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Glob", { pattern: "**", path: join(home, ".claude", "plugins", "data") }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Grep", { pattern: "token", path: join(home, ".claude", "plugins") }, HOST)).toBe(true);
    // A marketplace checkout's .git/config may hold a tokenised remote URL (review 7D opt2 nit).
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, ".claude", "plugins", "marketplaces", "acme", ".git", "config") }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(home, ".claude", "plugins", "cache", "p", "plugin.json") }, HOST)).toBe(false);
  });

  test("paths_spelled_as_the_cli_opens_them", () => {
    // 2.1.321's `P(e, r)`, ported from the bundle (`cli-paths.ts`): trimmed, `~` and `~/` only,
    // Windows' `/x/…` as `X:\…` (only with the slash after the letter), `normalize` or `resolve`.
    expect(cliResolve("  ~/.claude/x ", "/w", "/home/u", "linux")).toBe("/home/u/.claude/x");
    expect(cliResolve("~", "/w", "/home/u", "linux")).toBe("/home/u");
    expect(cliResolve("d/../e", "/w", "/home/u", "linux")).toBe("/w/e");
    expect(cliResolve("", "/w/", "/home/u", "linux")).toBe("/w/");
    expect(cliResolve("//a/./b/", "/w", "/home/u", "linux")).toBe("/a/b/");
    expect(cliResolve("a\0b", "/w", "/home/u", "linux")).toBeNull();
    expect(cliResolve("/c/Users/u/.claude", "C:\\w", "C:\\Users\\u", "win32")).toBe("C:\\Users\\u\\.claude");
    // A rooted path with no drive is on the CLI's cwd's drive (or share), not finisherd's: a
    // workspace on `C:` searching `/` searches `C:\` (the GitHub runner: finisherd on `D:`).
    expect(cliResolve("/c", "C:\\w", "C:\\Users\\u", "win32")).toBe("C:\\c");
    expect(cliResolve("/", "C:\\w", "C:\\Users\\u", "win32")).toBe("C:\\");
    expect(cliResolve("\\Users\\u\\.claude", "e:\\w", "C:\\Users\\u", "win32")).toBe("e:\\Users\\u\\.claude");
    expect(cliResolve("/x", "\\\\srv\\share\\w", "C:\\Users\\u", "win32")).toBe("\\\\srv\\share\\x");
    expect(cliResolve("D:\\x\\", "C:\\w", "C:\\Users\\u", "win32")).toBe("D:\\x\\");
    // `~\` is not expanded by the CLI (a name in the cwd), nor `$HOME`: both read as the home here.
    expect(cliResolve("~\\x", "C:\\w", "C:\\Users\\u", "win32")).toBe("C:\\w\\~\\x");
    expect(cliResolve("$HOME/x", "/w", "/home/u", "linux")).toBe("/w/$HOME/x");
    for (const t of ["$HOME/x", "${HOME}", "%USERPROFILE%\\x", "~\\x", "~root/x", "~~"]) expect(homeLike(t), t).toBe(true);
    for (const t of ["~", "~/x", "a/$HOME", "x~"]) expect(homeLike(t), t).toBe(false);
    // The kernel's view: links of the longest existing prefix followed; a dangling link, null.
    const real = join(tmp, "real");
    mkdirSync(real);
    dirLink(real, join(tmp, "link"));
    expect(kernelPath(join(tmp, "link", "missing", "x"))).toBe(join(real, "missing", "x"));
    // A dangling link: a file link off Windows; Windows without the symlink privilege cannot make
    // one (PC run at 3963230d, non-elevated `EPERM`), so that case is skipped there, as elsewhere.
    if (fileLink(join(tmp, "nowhere"), join(tmp, "dangling"))) expect(kernelPath(join(tmp, "dangling", "x"))).toBeNull();
  });

  // macOS's folding over this host's real paths with the posix path functions: a Windows host's
  // paths are not posix. The platform-stub file (`agent-cli-paths-platforms.test.ts`) and the Mac's
  // native probes cover macOS folding on every host.
  test.skipIf(WIN)("unicode_forms_fold_on_macos", async () => {
    // On macOS the file system opens an NFD spelling of an NFC name (review 7D-2 nit).
    const nfc = join(tmp, "Jos\u00e9");
    mkdirSync(join(nfc, ".claude"), { recursive: true });
    const h = (await resolveCliHome("claudeCode", "darwin", { HOME: nfc }))!;
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(ws, { recursive: true });
    const rule = cliHomeRule(h, ws, "darwin");
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(tmp, "Jose\u0301", ".claude", ".credentials.json") }, "darwin")).toBe(true);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(tmp, "JOS\u00c9", ".CLAUDE", ".credentials.json") }, "darwin")).toBe(true);
  });

  test("unconfined_guard_is_the_profiles_list_resolved (owner 2026-11-15; review 7D opus-r3 B1, S2, S6)", async () => {
    // Wiring, on this host's OS: `openSessionSandbox` takes the profile's own deny-read list for the
    // session input (`sandboxAgentDenyRead`, the Rust drift test holds the policy to it), resolves
    // every entry, and leaves the session's own folders usable. A linked `HOME`, a linked `~/.ssh`
    // (a dotfiles folder) and linked server data are refused by every spelling.
    const real = join(tmp, "real");
    const realHome = join(real, "u");
    const dots = join(tmp, "dotfiles", "ssh");
    const realData = join(real, "data");
    const project = join(tmp, "P");
    for (const d of [join(realHome, ".claude"), dots, join(realData, "auth"), join(realData, "agents", "OTHER"), project]) mkdirSync(d, { recursive: true });
    dirLink(dots, join(realHome, ".ssh"));
    dirLink(realHome, join(tmp, "home-link"));
    dirLink(realData, join(tmp, "data-link"));
    writeFileSync(join(dots, "id_ed25519"), "k");
    writeFileSync(join(realData, "auth", "local.key"), "k");
    writeFileSync(join(realData, "agents", "OTHER", "credential.json"), "{}");
    const home = join(tmp, "home-link");
    const serverData = join(tmp, "data-link");
    const status = sandboxStatus();
    const calls: { os: string; home: string; serverData: string }[] = [];
    const deps: SessionSandboxDeps = {
      serverData,
      projectDirOf: () => project,
      finPath: process.execPath,
      localEndpoint: WIN ? "\\\\.\\pipe\\finisher-test" : join(tmp, "fin.sock"),
      // `direct`: the CLI's file tools are the only bound.
      status: () => ({ ...status, agent: { kind: "disabled", reason: "profileNotReady" } }),
      platform: HOST,
      parent: homeVar(home),
      agentDenyEntries: (os, input) => (calls.push({ os, home: input.home!, serverData: input.serverData! }), sandboxAgentDenyEntries(os, input)),
    };
    const s = { id: "01S0000000000000000000000B", projectId: "P1", harness: "claudeCode", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(s, "claudeCode", deps)));
      expect(box.mode).toBe("direct");
      const rule = box.cliHome!;
      // The profile's list for this host's OS, the CLI's home and this server's data.
      expect(calls.length).toBeGreaterThan(0);
      for (const c of calls) expect(c).toMatchObject({ os: status.os, serverData });
      expect(calls.map((c) => c.home)).toContain(home);
      // Every entry of the profile's list, as written, is refused (or left to the CLI-home rule).
      const listed = sandboxAgentDenyRead(status.os, { sessionId: s.id, mode: "draft", harness: "claudeCode", projectDir: project, workspaceDir: box.workspace, sessionDir: join(serverData, "agents", s.id), serverData, home, libraryRoots: [], toolchains: [] });
      for (const d of listed) expect(rule.unconfined!.roots.includes(d) || rule.roots.includes(d) || rule.prefixes.includes(d), d).toBe(true);
      const ws = box.workspace;
      const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => project, platform: HOST });
      const ask = (tool: string, input: unknown, unconfined?: true | "cli") => Effect.runPromise(perms.explain(session("draft"), { tool, input, cliHome: rule, ...(unconfined === undefined ? {} : { unconfined }) }));
      const own = join(realData, "agents", s.id);
      for (const uc of [true, "cli"] as const) {
        for (const file_path of [
          join(home, ".ssh", "id_ed25519"),
          join(realHome, ".ssh", "id_ed25519"),
          join(dots, "id_ed25519"),
          join(serverData, "auth", "local.key"),
          join(realData, "auth", "local.key"),
          join(realData, "projects", "x", "project.fdb"),
          join(realData, "agents", "OTHER", "credential.json"),
          join(own, "credential.json"),
          join(project, "CLAUDE.md"),
        ]) {
          expect(await ask("Read", { file_path }, uc), `${uc} ${file_path}`).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.protected" });
        }
        // A search over a refused folder too, or above one (the dotfiles folder holding `ssh/`).
        expect(await ask("Grep", { pattern: "k", path: dots }, uc)).toMatchObject({ decision: "deny", rule: "cliHome.protected" });
        expect(await ask("Grep", { pattern: "k", path: join(tmp, "dotfiles") }, uc)).toMatchObject({ decision: "deny", rule: "cliHome.protected" });
        // The session's own folders the profile lets it use (`CLAUDE_CODE_TMPDIR` is in `tmp/`).
        for (const d of [join(own, "tmp"), join(serverData, "agents", s.id, "tmp")]) {
          expect((await ask("Read", { file_path: join(d, "x") }, uc)).decision, `${uc} read ${d}`).toBe("allow");
          expect((await ask("Write", { file_path: join(d, "x"), content: "x" }, uc)).reason, `${uc} write ${d}`).not.toBe("cliHome");
        }
        expect((await ask("Read", { file_path: join(own, "settings", "x") }, uc)).decision).toBe("allow");
        expect(await ask("Write", { file_path: join(own, "settings", "x"), content: "x" }, uc)).toMatchObject({ decision: "deny", rule: "cliHome.protected" });
        // A hardlink to a key (one link only until now, so the inventory needs `auth/` listed).
        const alias = join(ws, `keyalias-${uc}`);
        linkSync(join(realData, "auth", "local.key"), alias);
        expect(await ask("Read", { file_path: alias }, uc), `${uc} key alias`).toMatchObject({ decision: "deny", rule: "cliHome.aliased" });
        rmSync(alias);
      }
      // Confined (the launcher bounds these): not this rule's; the workspace readable either way.
      expect((await ask("Read", { file_path: join(realData, "auth", "local.key") })).reason).not.toBe("cliHome");
      expect((await ask("Read", { file_path: join(ws, "a.txt") }, true)).decision).toBe("allow");
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });

  test.skipIf(WIN)("the deny list's refusals reach JS as InvalidArg: an unresolvable link, a relative path, another OS (#874, Codex re-check 4 of 8834d4c5a)", () => {
    const home = join(tmp, "u");
    mkdirSync(home, { recursive: true });
    const status = sandboxStatus();
    const serverData = join(tmp, "data");
    const project = join(tmp, "P");
    const input = { sessionId: "01S0000000000000000000000E", mode: "draft", harness: "codex", projectDir: project, workspaceDir: join(project, "workspace", "s"), sessionDir: join(serverData, "agents", "s"), serverData, home, libraryRoots: [], toolchains: [] } as const;
    const code = (f: () => unknown): unknown => {
      try {
        f();
        return "not refused";
      } catch (e) {
        return (e as { code?: unknown }).code;
      }
    };
    expect(sandboxAgentDenyEntries(status.os, input as never).length).toBeGreaterThan(0);
    for (const call of [sandboxAgentDenyRead, sandboxAgentDenyEntries]) {
      expect(code(() => call(status.os, { ...input, secretFiles: ["keys/age.txt"] } as never))).toBe("InvalidArg");
      expect(code(() => call(status.os === "windows" ? "linux" : "windows", input as never))).toBe("InvalidArg");
    }
    symlinkSync("gone/../elsewhere", join(home, ".ssh"));
    for (const call of [sandboxAgentDenyRead, sandboxAgentDenyEntries]) expect(code(() => call(status.os, input as never))).toBe("InvalidArg");
  });

  test.skipIf(WIN)("a secret file inside the CLI's home stays on the unconfined guard (#874, Codex re-check 4 of 8834d4c5a)", async () => {
    // The CLI's own home is the CLI-home rule's, but a secret file the environment names
    // (`SOPS_AGE_KEY_FILE`) inside it is a deny of another kind: the guard keeps it.
    const home = join(tmp, "u");
    const secret = join(home, ".claude", "age.txt");
    mkdirSync(join(home, ".claude"), { recursive: true });
    writeFileSync(secret, "k");
    const status = sandboxStatus();
    const cli = (await resolveCliHome("claudeCode", HOST, homeVar(home)))!;
    const serverData = join(tmp, "data");
    const project = join(tmp, "P");
    const input = { sessionId: "01S0000000000000000000000D", mode: "draft", harness: "claudeCode", projectDir: project, workspaceDir: join(project, "workspace", "s"), sessionDir: join(serverData, "agents", "s"), serverData, home, libraryRoots: [], toolchains: [], secretFiles: [secret] } as const;
    const guard = await unconfinedGuard(input as never, status.os, cli, HOST);
    expect(guard.roots).toContain(secret);
    // The CLI's own home root itself is still the CLI-home rule's, not the guard's.
    expect(guard.roots).not.toContain(join(home, ".claude"));
  });

  test.skipIf(WIN)("a deny list that cannot be built refuses the start, never an empty guard (#874, Codex re-check 3 of abf8f38f6)", async () => {
    // `~/.ssh` a link through a missing folder and `..`: where it ends is not known, so the
    // profile's list (`sandboxAgentDenyRead`, native) throws. Unconfined, that list is the only
    // bound on the CLI's file tools: the open fails, it never runs with fewer roots.
    const home = join(tmp, "u");
    const project = join(tmp, "P");
    const serverData = join(tmp, "data");
    for (const d of [join(home, ".claude"), join(home, ".codex"), project, serverData]) mkdirSync(d, { recursive: true });
    symlinkSync("gone/../elsewhere", join(home, ".ssh"));
    const status = sandboxStatus();
    for (const harness of ["claudeCode", "codex"] as const) {
      const calls: string[] = [];
      const deps: SessionSandboxDeps = {
        serverData,
        projectDirOf: () => project,
        finPath: process.execPath,
        localEndpoint: join(tmp, "fin.sock"),
        status: () => ({ ...status, agent: { kind: "disabled", reason: "profileNotReady" } }),
        platform: HOST,
        parent: homeVar(home),
        agentDenyEntries: (os, input) => (calls.push(input.home!), sandboxAgentDenyEntries(os, input)),
      };
      const s = { id: "01S0000000000000000000000C", projectId: "P1", harness, mode: "draft" } as unknown as Session;
      const scope = await Effect.runPromise(Scope.make());
      try {
        const opened = await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox(s, harness, deps)));
        expect(calls.length, harness).toBeGreaterThan(0);
        expect(Exit.isFailure(opened), harness).toBe(true);
        expect(String(Exit.isFailure(opened) ? opened.cause : ""), harness).toMatch(/cannot be resolved/);
      } finally {
        await Effect.runPromise(Scope.close(scope, Exit.void));
      }
    }
  });

  test("two layers (owner 2026-11-15): confined, the guard is the CLI home's; unconfined, the whole list", async () => {
    // With `CLAUDE_CONFIG_DIR` the CLI process runs under the launcher with its grant, so another
    // CLI's home, a store it does not resolve and a workspace alias are the OS's to bound (the
    // agent's own shell reads the workspace as the CLI does); unconfined, the guard refuses them.
    const home = join(tmp, "u");
    const cfg = join(home, ".claude-work");
    const project = join(tmp, "P");
    const ws = join(project, "workspace", "S1");
    for (const d of [join(cfg, "skills", "x"), join(home, ".codex"), ws]) mkdirSync(d, { recursive: true });
    const cred = join(cfg, ".credentials.json");
    writeFileSync(cred, "{}");
    writeFileSync(join(home, ".codex", "auth.json"), "{}");
    linkSync(cred, join(ws, "alias.json"));
    const rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg }))!, ws, HOST);
    const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => project, platform: HOST });
    const ask = (input: unknown, unconfined?: true | "cli") => Effect.runPromise(perms.explain(session("draft"), { tool: "Read", input, cliHome: rule, ...(unconfined === undefined ? {} : { unconfined }) }));
    for (const file_path of [join(home, ".codex", "auth.json"), join(ws, "alias.json"), join(home, "AppData", "Roaming", "Anthropic", "credentials", "w.json")]) {
      expect((await ask({ file_path })).decision, `confined ${file_path}`).toBe("allow");
      for (const uc of [true, "cli"] as const) expect(await ask({ file_path }, uc), `${uc} ${file_path}`).toMatchObject({ decision: "deny", reason: "cliHome" });
    }
    for (const uc of [undefined, true, "cli"] as const) {
      expect(await ask({ file_path: cred }, uc), `${uc}`).toMatchObject({ decision: "deny", reason: "cliHome" });
      expect((await ask({ file_path: join(cfg, "skills", "x", "SKILL.md") }, uc)).decision).toBe("allow");
    }
  });

  test("a CLI-home folder the inventory walks that lies in an agent-writable root refuses the session at its start (review 7D codexo-12 C)", async () => {
    // `~/.claude/unknown-folder` linked to the session's own workspace: the agent could plant a
    // link there and lock every reader of the shared home out (`incomplete`). The layout is refused
    // when the sandbox opens, naming the folder and the fix; an ordinary home opens.
    const home = join(tmp, "u");
    const project = join(tmp, "P");
    const serverData = join(tmp, "data");
    for (const d of [join(home, ".claude"), project, serverData]) mkdirSync(d, { recursive: true });
    const status = sandboxStatus();
    const deps: SessionSandboxDeps = {
      serverData,
      projectDirOf: () => project,
      finPath: process.execPath,
      localEndpoint: WIN ? "\\\\.\\pipe\\finisher-test" : join(tmp, "fin.sock"),
      status: () => ({ ...status, agent: { kind: "disabled", reason: "profileNotReady" } }),
      platform: HOST,
      parent: homeVar(home),
    };
    const s = { id: "01S0000000000000000000000C", projectId: "P1", harness: "claudeCode", mode: "draft" } as unknown as Session;
    const open = async () => {
      const scope = await Effect.runPromise(Scope.make());
      try {
        return await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox(s, "claudeCode", deps)));
      } finally {
        await Effect.runPromise(Scope.close(scope, Exit.void));
      }
    };
    const first = await open();
    expect(Exit.isSuccess(first), JSON.stringify(Exit.isFailure(first) ? first.cause : null)).toBe(true);
    const store = join(project, "workspace", s.id, "store");
    mkdirSync(store, { recursive: true });
    dirLink(store, join(home, ".claude", "unknown-folder"));
    const refused = await open();
    expect(Exit.isFailure(refused)).toBe(true);
    const cause = JSON.stringify(Exit.isFailure(refused) ? refused.cause : null);
    expect(cause).toContain("PROVIDER_UNAVAILABLE");
    expect(cause).toContain("inventoryWritable");
    expect(cause).toContain("unknown-folder");
  });

  test("an unknown project folder denies a CLI file tool (review 7D opt2 S3)", async () => {
    const home = join(tmp, "u");
    mkdirSync(join(home, ".claude"), { recursive: true });
    const rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, join(tmp, "P", "workspace", "S1"), HOST);
    const perms = providerPermissions({ rules: source([allowAll]), dirOf: () => undefined, platform: HOST });
    for (const input of [{ file_path: "notes.md" }, { file_path: join(home, ".claude", ".credentials.json") }, { file_path: "../../.claude/.credentials.json" }]) {
      expect((await Effect.runPromise(perms.explain(session("draft"), { tool: "Read", input, cliHome: rule }))), JSON.stringify(input)).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.unresolvable" });
    }
  });

  test("encoded_workspace_as_the_cli_names_it", () => {
    // Verified on 2.1.321 (Task 19 Step 0): every character but `[A-Za-z0-9]` becomes `-`.
    expect(encodeProjectPath("/home/u/wt-sp7e2/A/project/workspace/01J0")).toBe("-home-u-wt-sp7e2-A-project-workspace-01J0");
    expect(encodeProjectPath("/a.b_c d")).toBe("-a-b-c-d");
  });
});

describe("the backstop (spec §7.4, owner question O3)", () => {
  const line = (o: unknown): CliLine => decodeLine(JSON.stringify(o)) as CliLine;
  const use = (id: string, name: string) => line({ type: "assistant", session_id: "s", parent_tool_use_id: null, message: { id: "m", model: "claude-opus-5-5", role: "assistant", content: [{ type: "tool_use", id, name, input: { file_path: "a" } }] } });
  const result = (id: string, isError = false) => line({ type: "user", session_id: "s", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: "ok", is_error: isError }] } });

  test("file_tool_without_answered_approval_kills_instance (the mapper's half)", () => {
    // `session.ts` stops the instance (`notice {unapprovedTool}`, group killed, turn failed) when
    // `unapproved` names a call: tested end to end in `agent-claude-session.test.ts`.
    const port = claudePermissions();
    const m = new LineMapper(undefined, { asked: () => false, approved: (id) => port.approved?.(id) === true, turnEnded: () => undefined });
    m.map(use("t1", "Edit"));
    expect(m.unapproved(result("t1"))).toEqual({ tool: "Edit", toolUseId: "t1", why: "unapproved" });
    // A refusal is no completion.
    expect(m.unapproved(result("t1", true))).toBeNull();
    // Every native tool of `--tools` that the settings' `ask` list routes is the backstop's
    // (review 7D-1 S2): a hook's allow must not skip a `deny tool:WebFetch(*)` either.
    for (const [id, tool] of [["t2", "WebFetch"], ["t2s", "WebSearch"], ["t2k", "Skill"]] as const) {
      m.map(use(id, tool));
      expect(m.unapproved(result(id)), tool).toEqual({ tool, toolUseId: id, why: "unapproved" });
    }
    // A user's own MCP tool is recorded only (owner question O2): not the backstop's.
    m.map(use("t2m", "mcp__usersrv__lookup"));
    expect(m.unapproved(result("t2m"))).toBeNull();
    // An approval Finisher answered (allow) lets it complete.
    m.map(use("t3", "Write"));
    port.request("r3", { subtype: "can_use_tool", tool_name: "Write", input: { file_path: "a" }, tool_use_id: "t3" } as never);
    const [ev] = port.request("r4", { subtype: "can_use_tool", tool_name: "Read", input: { file_path: "a" }, tool_use_id: "t4" } as never).events ?? [];
    void ev;
    port.respond("r3#1", { kind: "approval", allow: true });
    expect(m.unapproved(result("t3"))).toBeNull();
    // A denied one does not.
    m.map(use("t4", "Read"));
    port.respond("r4#2", { kind: "approval", allow: false });
    expect(m.unapproved(result("t4"))).toEqual({ tool: "Read", toolUseId: "t4", why: "unapproved" });
  });
});

test("the production wiring gives the guard darwin's mount table, and no other OS's (review 7D codexo-16 A1)", async () => {
  const { hostMountTableFor } = await import("../src/agent/cli-home.ts");
  const table = () => ["/"];
  expect(hostMountTableFor("darwin", table)).toBe(table);
  expect(hostMountTableFor("linux", table)).toBeUndefined();
  expect(hostMountTableFor("win32", table)).toBeUndefined();
  const { hostEnv } = await import("../src/agent/cli-kernel.ts");
  if (process.platform === "darwin") {
    // Loaded with fin-node (`cli-home.ts`): the host env reads getfsstat's table.
    expect(hostEnv("darwin").mounts?.()).toContain("/");
  } else {
    expect(hostEnv("darwin").mounts).toBeUndefined();
  }
});

describe("the chosen home (#874, owner decision B)", () => {
  const settingsWith = (data: string, agents: Record<string, unknown>) => writeFileSync(join(data, "settings.json"), JSON.stringify({ agents }));

  test("home_precedence: the setting, then finisherd's variable, then the login shell's, then the default (both CLIs)", async () => {
    const data = join(tmp, "data");
    mkdirSync(data, { mode: 0o700 });
    const home = join(tmp, "home");
    for (const [harness, name, def] of [["claudeCode", "CLAUDE_CONFIG_DIR", join(home, ".claude")], ["codex", "CODEX_HOME", join(home, ".codex")]] as const) {
      const set = join(tmp, `${harness}-set`);
      const own = join(tmp, `${harness}-own`);
      const login = join(tmp, `${harness}-login`);
      const key = harness === "claudeCode" ? "claudeCode" : "codex";
      const dirOf = async (parent: NodeJS.ProcessEnv, homes: Record<string, string> = {}) =>
        (await resolveCliHome(harness, HOST, await cliHomeParent(harness, data, HOST, parent, async () => homes)))!.dir;
      settingsWith(data, {});
      expect(await dirOf(homeVar(home))).toBe(def);
      expect(await dirOf(homeVar(home), { [name]: login })).toBe(login);
      expect(await dirOf({ ...homeVar(home), [name]: own }, { [name]: login })).toBe(own);
      settingsWith(data, { [key]: { home: set } });
      expect(await dirOf({ ...homeVar(home), [name]: own }, { [name]: login })).toBe(set);
      // `~/` is this account's home; the CLI's own environment names the chosen one.
      expect(chooseCliHome(harness, HOST, {}, { setting: set })).toEqual({ value: set, source: "setting" });
      expect(cliEnv(harness, HOST, withCliHome(harness, homeVar(home), { value: set }))[name]).toBe(set);
      // A relative value, from wherever it comes, is refused, its fix naming the source.
      for (const [o, parent, fix] of [
        [{ setting: "rel/home" }, {}, /settings\.json/],
        [{}, { [name]: "rel/home" }, /finisherd's environment/],
        [{ login: { [name]: "rel/home" } }, {}, /shell's startup files/],
      ] as const) {
        expect(() => chooseCliHome(harness, HOST, parent, o)).toThrow(expect.objectContaining({ code: "PROVIDER_UNAVAILABLE", details: expect.objectContaining({ reason: "relativeHome" }), fix: expect.stringMatching(fix) }));
      }
    }
  });

  test("a_home_with_a_line_break_is_refused (review of e1c555581): homeHasNewline, never the default", () => {
    for (const [harness, name] of [["claudeCode", "CLAUDE_CONFIG_DIR"], ["codex", "CODEX_HOME"]] as const) {
      for (const bad of ["/a\n/b", "/a\r", "/a\r\n/b"]) {
        for (const [o, parent, fix] of [
          [{ login: { [name]: bad } }, {}, /shell's startup files/],
          [{}, { [name]: bad }, /finisherd's environment/],
          [{ setting: bad }, {}, /settings\.json/],
        ] as const) {
          expect(() => chooseCliHome(harness, HOST, parent, o)).toThrow(expect.objectContaining({ code: "PROVIDER_UNAVAILABLE", details: expect.objectContaining({ reason: "homeHasNewline" }), fix: expect.stringMatching(fix) }));
        }
      }
    }
  });

  test("guard_protects_the_setting_chosen_home: a file tool in it is denied, the default home's folder no longer the CLI's", async () => {
    const data = join(tmp, "data");
    mkdirSync(data, { mode: 0o700 });
    const chosen = join(tmp, "chosen-claude");
    mkdirSync(chosen);
    writeFileSync(join(chosen, ".credentials.json"), "{}");
    settingsWith(data, { claudeCode: { home: chosen } });
    const ws = join(tmp, "P", "workspace", "S1");
    mkdirSync(ws, { recursive: true });
    const h = (await resolveCliHome("claudeCode", HOST, await cliHomeParent("claudeCode", data, HOST, homeVar(join(tmp, "home")), async () => ({}))))!;
    expect(h.dir).toBe(chosen);
    expect(h.roots).toContain(chosen);
    const rule = cliHomeRule(h, ws, HOST);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(chosen, ".credentials.json") }, HOST)).toBe(true);
    expect(cliHomeDenied(rule, ws, "Read", { file_path: join(chosen, "settings.json") }, HOST)).toBe(true);
    // Without the setting the same file is no CLI home's (the default home is guarded instead).
    settingsWith(data, {});
    const d = (await resolveCliHome("claudeCode", HOST, await cliHomeParent("claudeCode", data, HOST, homeVar(join(tmp, "home")), async () => ({}))))!;
    expect(d.dir).toBe(join(tmp, "home", ".claude"));
  });
});
