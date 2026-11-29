// The Claude Code launch plan (plan 7D Task 4, reworked by Task 19 for the user's own home;
// Decisions 1, 2, 4, 5, 7, 10, 12, 15, 21): the argv
// per OS and mode, the role's allow-set as `--tools`, the session settings file written from a
// typed schema, the role prompt in a file, the money backstop, the extra environment held to
// the session contract, and the session ULID carried losslessly as the CLI's UUID.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { Effect } from "effect";
import fc from "fast-check";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
// Every `rename` and `writeFile` of `writeLaunchFiles` passes through these, so the write-order
// test sees each step of the write.
const fsSpy = vi.hoisted(() => ({ before: undefined as undefined | ((from: string, to: string) => void | Promise<void>), writes: [] as string[] }));
vi.mock("node:fs/promises", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs/promises")>();
  const rename: typeof real.rename = async (from, to) => {
    await fsSpy.before?.(String(from), String(to));
    return real.rename(from, to);
  };
  const writeFile = ((path: Parameters<typeof real.writeFile>[0], ...rest: unknown[]) => {
    fsSpy.writes.push(String(path));
    return (real.writeFile as (...a: unknown[]) => Promise<void>)(path, ...rest);
  }) as typeof real.writeFile;
  return { ...real, default: { ...real, rename, writeFile }, rename, writeFile };
});

import type { SessionSpec } from "../src/agent/adapter.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import {
  CLI_TOOLS,
  checkSettings,
  DISALLOWED_TOOLS,
  type LaunchContext,
  launchPlan,
  sessionUlid,
  sessionUuid,
  writeLaunchFiles,
} from "../src/agent/claude/launch.ts";
import type { ProbeResult } from "../src/agent/claude/probe-types.ts";
import { cliTmpOfTmpdir } from "../src/agent/cli-tmp.ts";
import { probeFlagsHash } from "../src/agent/claude/probe.ts";
import { instanceSandbox, parseSandboxStatus, sandboxKeys, sandboxNotice, unconfinedBash } from "../src/agent/claude/bash-sandbox.ts";
import { FakeAdapter, type FakeScript } from "../src/agent/fake.ts";
import { assertSessionEnv, sessionEnv } from "../src/agent/sandbox.ts";
import { cliEnv, resolveCliHome } from "../src/agent/cli-home.ts";
import { CLAUDE_CODE_ENV, harnessExtra, NEVER_IN_SESSION, sessionShell } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { makeRuntime, META, PEOPLE, planner } from "./support/runtime-doubles.ts";

type Os = "linux" | "darwin" | "win32";

// Task 0's synthetic id: a ULID's 128 bits as a (non-v4) UUID, accepted by 2.1.321.
const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const UUID = "019311f2-dc74-254d-63e1-194e81be77df";
const EDITOR = ["fin", "workspace_read", "workspace_write", "workspace_list", "Read", "Write", "Grep", "Edit", "Bash", "Glob"];
const ROOT: Record<Os, string> = { linux: "/srv/data/agents", darwin: "/Users/x/data/agents", win32: "C:\\data\\agents" };
const BIN: Record<Os, string> = { linux: "/opt/claude/bin/claude", darwin: "/opt/claude/bin/claude", win32: "C:\\claude\\claude.exe" };
const TMP: Record<Os, string> = {
  linux: `/srv/data/agents/${SID}/tmp`,
  darwin: `/Users/x/data/agents/${SID}/tmp`,
  win32: `C:\\data\\agents\\${SID}\\tmp`,
};
/** Claude Code's CLI temporary directory, outside server data (`cli-tmp.ts`, #189). */
const CLI_TMP: Record<Os, string> = { linux: `/run/user/1000/fin-cli-ab/${SID}`, darwin: `/private/var/folders/T/fin-cli-ab/${SID}`, win32: `C:\\Temp\\fin-cli-ab\\${SID}` };
const SETTINGS: Record<Os, string> = {
  linux: `/srv/data/agents/${SID}/settings`,
  darwin: `/Users/x/data/agents/${SID}/settings`,
  win32: `C:\\data\\agents\\${SID}\\settings`,
};
const sep = (os: Os) => (os === "win32" ? "\\" : "/");
const DISALLOWED =
  "Task,Agent,Workflow,SendMessage,Cron*,ScheduleWakeup,Monitor,EnterWorktree,ExitWorktree,AskUserQuestion,NotebookEdit,ToolSearch," +
  "EnterPlanMode,ExitPlanMode,ListAgents,ReportFindings,TaskStop";

const session = { id: SID, harness: "claudeCode" } as Session;
const PROBE: ProbeResult = { version: "2.1.321", permissionPath: "stdio", tools: [], models: [], capabilities: [] };
const spec = (over: Partial<SessionSpec> = {}, os: Os = "linux"): SessionSpec => ({
  sessionId: SID,
  projectId: "P1",
  model: "default",
  role: "editor",
  mode: "draft",
  system: "You are Finisher's editor. ROLE-PROMPT-MARKER",
  cwd: `/p/workspace/${SID}`,
  // The sandbox's `TMPDIR` (the only name the launch plan reads from the session environment).
  env: { TMPDIR: TMP[os] },
  providerRef: null,
  tools: EDITOR,
  ...over,
});
const ctx = (os: Os, over: Partial<LaunchContext> = {}): LaunchContext => ({
  binary: BIN[os],
  cliTmp: CLI_TMP[os],
  remainingMoneyMicros: null,
  planSignIn: true,
  ...over,
});
const plan = (os: Os = "linux", s: Partial<SessionSpec> = {}, c: Partial<LaunchContext> = {}, p: Partial<ProbeResult> = {}) =>
  launchPlan(session, spec(s, os), { ...PROBE, ...p }, os, ctx(os, c));
const flag = (argv: readonly string[], name: string): string | undefined => {
  const i = argv.indexOf(name);
  return i < 0 ? undefined : argv[i + 1];
};
const file = (p: ReturnType<typeof plan>, name: string) => p.files.find((f) => f.path.endsWith(name))!;
const ask = (p: ReturnType<typeof plan>) => (JSON.parse(file(p, "claude.json").body) as { permissions: { ask: string[] } }).permissions.ask;
const caught = (f: () => unknown): FinError => {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a failure");
};

function golden(os: Os, tools: string, opts: { restricted?: boolean; prompt?: string; tail?: string[]; mode?: "auto" | "manual" } = {}): string[] {
  const s = SETTINGS[os] + sep(os);
  return [
    BIN[os],
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--permission-mode",
    opts.mode ?? "auto",
    "--permission-prompts",
    "host",
    "--permission-prompt-tool",
    opts.prompt ?? "stdio",
    ...(opts.restricted ? ["--restricted"] : ["--setting-sources", "user"]),
    "--settings",
    `${s}claude.json`,
    "--mcp-config",
    `${s}mcp.json`,
    "--tools",
    tools,
    "--disallowedTools",
    DISALLOWED,
    "--append-system-prompt-file",
    `${s}role.md`,
    "--model",
    "default",
    ...(opts.tail ?? ["--session-id", UUID]),
  ];
}

const EDITOR_TOOLS = "Read,Edit,Write,Glob,Grep,Bash,Skill";
const MANUAL: Partial<LaunchContext> = { mode: "manual" };
const settingsOf = (p: ReturnType<typeof plan>) => JSON.parse(file(p, "claude.json").body) as { permissions: Record<string, unknown>; sandbox?: Record<string, unknown> };

describe("Claude Code launch plan", () => {
  test.each(["linux", "darwin", "win32"] as const)("argv_matches_decision_1 (%s)", (os) => {
    // Plan 7D Task 19 (Step 0, 2.1.321): `--setting-sources user` alone keeps the workspace's
    // `.mcp.json` and `CLAUDE.md` out, so no `--strict-mcp-config`; the user's skills and
    // commands load, so no `--disable-slash-commands`. 7D Task 20: auto mode by default, Claude
    // Code's own `Bash` for a role that runs commands, no Finisher shell.
    const p = plan(os);
    expect(p.argv).toEqual(golden(os, EDITOR_TOOLS));
    expect(p.argv).not.toContain("--strict-mcp-config");
    expect(p.argv).not.toContain("--disable-slash-commands");
    expect(p.argv.some((a) => a.startsWith("--add-dir") || a.startsWith("--dangerously"))).toBe(false);
    expect(p.tools).toEqual(["Read", "Edit", "Write", "Glob", "Grep", "Bash", "Skill"]);
    expect(JSON.parse(file(p, "mcp.json").body)).toEqual({ mcpServers: { finisher: { type: "sdk", name: "finisher" } } });
    expect(p.mcpTools).toEqual([]);
    // The probe's `--restricted` variant replaces `--setting-sources user` and nothing else.
    expect(plan(os, {}, {}, { restricted: true }).argv).toEqual(golden(os, EDITOR_TOOLS, { restricted: true }));
  });

  test("auto_mode_is_the_default", () => {
    // AM-1 (owner D2a): no setting → `--permission-mode auto`, `defaultMode: "auto"`, no `ask`.
    for (const os of ["linux", "darwin", "win32"] as const) {
      const p = plan(os);
      expect(flag(p.argv, "--permission-mode")).toBe("auto");
      expect(p.mode).toBe("auto");
      expect(settingsOf(p).permissions).toEqual({ defaultMode: "auto", blockWritesOutsideWorkingDirectories: true });
      expect(p.asked).toEqual([]);
    }
  });

  test("manual_mode_golden", () => {
    // The old golden, with `Bash` for a role that runs commands; every `--tools` tool asks.
    for (const os of ["linux", "darwin", "win32"] as const) {
      const p = plan(os, {}, MANUAL);
      expect(p.argv).toEqual(golden(os, EDITOR_TOOLS, { mode: "manual" }));
      expect(ask(p)).toEqual(["Read", "Edit", "Write", "Glob", "Grep", "Bash", "Skill"]);
      expect(p.asked).toEqual(p.tools);
      expect(settingsOf(p).permissions.defaultMode).toBe("default");
    }
  });

  test("auto_settings_have_no_ask_rules", () => {
    // No hybrid rules: an `ask` rule would skip the classifier for its tool; nothing can add one back.
    for (const tools of [EDITOR, [...CLI_TOOLS], ["Read"], []]) expect(settingsOf(plan("linux", { tools })).permissions.ask).toBeUndefined();
    const good = settingsOf(plan());
    expect(caught(() => checkSettings({ ...good, permissions: { ...good.permissions, ask: ["Bash"] } })).details).toMatchObject({ issue: "askInAuto" });
  });

  test("flags_hash_differs_by_mode", () => {
    expect(probeFlagsHash("linux", { mode: "auto" })).not.toBe(probeFlagsHash("linux", { mode: "manual" }));
    expect(probeFlagsHash("linux")).toBe(probeFlagsHash("linux", { mode: "auto" }));
    const keys = sandboxKeys("linux", "/fin/server.sock");
    expect(probeFlagsHash("linux", { mode: "auto", ...(keys === undefined ? {} : { bashSandboxKeys: keys }) })).not.toBe(probeFlagsHash("linux", { mode: "auto" }));
  });

  test("bash_in_tools_for_command_roles", () => {
    // AM-13 (owner Q1(b)): `Bash` joins `--tools` when the role names `Bash` or `fin`.
    for (const os of ["linux", "darwin", "win32"] as const) {
      for (const tools of [EDITOR, ["Bash"], ["fin", "Read"], ["fin"]]) {
        const p = plan(os, { tools });
        expect(flag(p.argv, "--tools")!.split(",")).toContain("Bash");
        expect(p.tools).toContain("Bash");
        expect(p.dropped).toEqual([]);
      }
      const manual = plan(os, { tools: ["fin", "workspace_read", "Read", "Grep"] }, MANUAL);
      expect(flag(manual.argv, "--tools")).toBe("Read,Grep,Bash,Skill");
      expect(ask(manual)).toEqual(["Read", "Grep", "Bash", "Skill"]);
    }
  });

  test("no_bash_for_roles_without_commands", () => {
    for (const tools of [["Read"], ["Read", "workspace_read"], ["WebFetch", "Glob"], []]) {
      const p = plan("linux", { tools });
      expect(p.tools).not.toContain("Bash");
      expect(flag(p.argv, "--tools")!.split(",")).not.toContain("Bash");
    }
  });

  test("mcp_shell_not_served", () => {
    // Q-C: Finisher's brokered shell is gone; only the `approve` fallback is ever served.
    for (const os of ["linux", "darwin", "win32"] as const) {
      for (const c of [{}, MANUAL]) {
        const p = plan(os, { tools: [...CLI_TOOLS, "fin"] }, c);
        expect(p.mcpTools).toEqual([]);
        expect(JSON.stringify(p)).not.toContain("mcp__finisher__shell");
      }
      expect(plan(os, {}, {}, { permissionPath: "mcp" }).mcpTools).toEqual(["mcp__finisher__approve"]);
    }
  });

  test("skill_tool_asks", () => {
    // Plan 7D Task 19: `Skill` joins every session's `--tools` (the user's skills) and asks in
    // manual mode like every tool; it is off the deny list.
    for (const tools of [EDITOR, ["Read"], []]) {
      const p = plan("linux", { tools }, MANUAL);
      expect(p.tools.at(-1)).toBe("Skill");
      expect(ask(p)).toContain("Skill");
      expect(flag(p.argv, "--disallowedTools")!.split(",")).not.toContain("Skill");
    }
  });

  test("tools_is_role_allow_set_intersection", () => {
    const p = plan("linux", { tools: ["WebSearch", "fin", "Read", "NotARealTool", "workspace_write", "Bash", "WebFetch"] });
    // In the CLI's mapped order, whatever the role's order.
    expect(flag(p.argv, "--tools")).toBe("Read,WebFetch,WebSearch,Bash,Skill");
    expect(p.mcpTools).toEqual([]);
    // `fin` and `workspace_*` are the built-in agent's names (a CLI reaches `fin` through its
    // `Bash`): not CLI tools, not noticed. Anything else unknown is dropped and noticed.
    expect(p.dropped).toEqual(["NotARealTool"]);
    expect(p.argv.join(" ")).not.toContain("NotARealTool");
    expect(JSON.stringify(p.files)).not.toContain("NotARealTool");
    // No allow-set recorded: no mapped tool (fails closed), never the CLI's default set; `Skill`
    // only (Task 19), which asks.
    const { tools: _, ...untooled } = spec();
    const none = launchPlan(session, untooled, PROBE, "linux", ctx("linux"));
    expect(flag(none.argv, "--tools")).toBe("Skill");
    expect(none.mcpTools).toEqual([]);
    expect(CLI_TOOLS).toEqual(["Read", "Edit", "Write", "Glob", "Grep", "WebFetch", "WebSearch", "Bash"]);
  });

  test("disallowed_lists_agentic_tools_without_mcp_wildcard", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const p = plan(os, { tools: [...CLI_TOOLS] });
      const denied = flag(p.argv, "--disallowedTools")!.split(",");
      expect(denied).toEqual([...DISALLOWED_TOOLS]);
      for (const t of ["Task", "Agent", "Workflow", "SendMessage", "Cron*", "ScheduleWakeup", "Monitor", "EnterWorktree", "ExitWorktree"]) {
        expect(denied).toContain(t);
      }
      for (const t of ["AskUserQuestion", "NotebookEdit", "ToolSearch", "EnterPlanMode", "ExitPlanMode", "ListAgents", "ReportFindings", "TaskStop"]) {
        expect(denied).toContain(t);
      }
      expect(denied).not.toContain("Skill");
      // Deny beats allow: an `mcp__*` deny would also remove Finisher's own server's tools.
      expect(denied.some((d) => d.startsWith("mcp"))).toBe(false);
      expect(denied.filter((d) => p.tools.includes(d))).toEqual([]);
    }
  });

  test("settings_file_contents", async () => {
    const p = plan("linux", { tools: ["Read", "Bash", "Glob"] }, MANUAL);
    const settings = file(p, "claude.json");
    expect(settings.path).toBe(`${SETTINGS.linux}/claude.json`);
    // Plan 7D Task 19: no `disableAllHooks`, `autoMemoryEnabled`, `attribution` or
    // `cleanupPeriodDays` (the user's own hooks, memory, attribution and retention apply).
    expect(JSON.parse(settings.body)).toEqual({
      crossSessionInbound: "refuse",
      permissions: { defaultMode: "default", blockWritesOutsideWorkingDirectories: true, ask: ["Read", "Glob", "Bash", "Skill"] },
      env: {},
    });
    const body = JSON.parse(settings.body) as { permissions: Record<string, unknown> };
    expect(body.permissions.deny).toBeUndefined();
    expect(body.permissions.allow).toBeUndefined();
    // In manual mode every enabled tool asks (Decision 4), whatever the role.
    for (const os of ["linux", "win32"] as const) {
      const all = plan(os, { tools: [...CLI_TOOLS] }, MANUAL);
      expect(ask(all)).toEqual([...CLI_TOOLS, "Skill"]);
      expect(ask(all)).toEqual(all.tools);
    }

  });

  test("settings_files_are_written_whole_and_private", async () => {
    // Written 0600, temp-then-rename, into `settings/` (the sandbox's protected, read-only root):
    // at every step the final name holds the old file or the whole new one, never anything else,
    // and no name but the final ones and the one being written exists.
    const tmp = mkdtempSync(join(tmpdir(), "claude-launch-"));
    const unix = process.platform !== "win32";
    try {
      const dirs = sessionDirs(join(tmp, "agents"), SID);
      mkdirSync(dirs.settings, { recursive: true, mode: 0o700 });
      writeFileSync(join(dirs.settings, "claude.json"), "stale", { mode: 0o644 });
      const local = launchPlan(session, spec({ env: { TMPDIR: dirs.tmp } }), PROBE, process.platform, ctx("linux"));
      for (const f of local.files) expect(f.path.startsWith(dirs.settings)).toBe(true);
      const finals = new Set(local.files.map((f) => f.path));
      const renamed: string[] = [];
      fsSpy.writes = [];
      fsSpy.before = (from, to) => {
        const f = local.files.find((x) => x.path === to)!;
        expect(f).toBeDefined();
        expect(finals.has(from)).toBe(false);
        expect(from.startsWith(`${to}.`)).toBe(true);
        // The temporary name is whole and private before it takes the final name.
        expect(readFileSync(from, "utf8")).toBe(f.body);
        if (unix) expect(statSync(from).mode & 0o777).toBe(0o600);
        // The final name still holds the old file (or none); written ones are whole and private.
        for (const g of local.files) {
          let body: string | undefined;
          try {
            body = readFileSync(g.path, "utf8");
          } catch {
            body = undefined;
          }
          const done = renamed.includes(g.path);
          if (done) {
            expect(body).toBe(g.body);
            if (unix) expect(statSync(g.path).mode & 0o777).toBe(0o600);
          } else expect(body === undefined || (g.path.endsWith("claude.json") && body === "stale")).toBe(true);
        }
        const names = readdirSync(dirs.settings).map((n) => join(dirs.settings, n));
        expect(names.filter((n) => !finals.has(n))).toEqual([from]);
        renamed.push(to);
      };
      await writeLaunchFiles(local, process.platform);
      expect(renamed).toEqual(local.files.map((f) => f.path));
      // Nothing is ever written at a final name directly.
      expect(fsSpy.writes.filter((w) => finals.has(w))).toEqual([]);
      expect(readdirSync(dirs.settings).sort()).toEqual(["claude.json", "mcp.json", "role.md"]);
      for (const f of local.files) {
        expect(readFileSync(f.path, "utf8")).toBe(f.body);
        if (unix) expect(statSync(f.path).mode & 0o777).toBe(0o600);
      }

      // A rename that fails leaves the old file and no temporary name behind.
      writeFileSync(join(dirs.settings, "claude.json"), "stale", { mode: 0o600 });
      fsSpy.before = () => {
        throw Object.assign(new Error("EIO"), { code: "EIO" });
      };
      await expect(writeLaunchFiles(local, process.platform)).rejects.toThrow("EIO");
      expect(readFileSync(join(dirs.settings, "claude.json"), "utf8")).toBe("stale");
      expect(readdirSync(dirs.settings).sort()).toEqual(["claude.json", "mcp.json", "role.md"]);
    } finally {
      fsSpy.before = undefined;
      rmSync(tmp, { recursive: true, force: true });
    }
  });

  test("settings_paths_and_tmpdir_are_the_sandboxes", () => {
    // The `settings/` paths come from the sandbox's own `TMPDIR`, so they cannot name another
    // directory than the one the sandbox protects; `CLAUDE_CODE_TMPDIR` is the sandbox's CLI
    // temporary directory outside server data (#189), never `TMPDIR`.
    for (const os of ["linux", "darwin", "win32"] as const) {
      const p = plan(os);
      expect(p.env.CLAUDE_CODE_TMPDIR).toBe(CLI_TMP[os]);
      expect(p.env.CLAUDE_CODE_TMPDIR).not.toBe(TMP[os]);
      for (const f of p.files) expect(f.path.startsWith(SETTINGS[os] + sep(os))).toBe(true);
    }
    const other = "01JC8Z5Q3M4N6P7R8S9T0VWXY0";
    for (const env of [
      {},
      { TMPDIR: "" },
      { TMPDIR: "tmp" },
      { TMPDIR: `agents/${SID}/tmp` },
      { TMPDIR: `/srv/data/agents/${other}/tmp` },
      { TMPDIR: `/srv/data/agents/${SID}/provider` },
      { TMPDIR: `/srv/data/agents/x/../${SID}/tmp` },
      { TMPDIR: `/srv/data/agents/${SID}/tmp/` },
      { TMPDIR: `/srv/data/other/${SID}/tmp` },
    ]) {
      expect(caught(() => launchPlan(session, spec({ env }), PROBE, "linux", ctx("linux"))).code).toBe("SANDBOX_ENV");
    }
    // Spelled for the OS: a POSIX `TMPDIR` is not a Windows session's.
    expect(caught(() => launchPlan(session, spec({ env: { TMPDIR: TMP.linux } }), PROBE, "win32", ctx("win32"))).code).toBe("SANDBOX_ENV");
  });

  test("settings_body_is_schema_checked", () => {
    // Task 0: one wrongly typed known key makes `-p` drop the whole file silently.
    const good = JSON.parse(file(plan("linux", {}, MANUAL), "claude.json").body) as Record<string, unknown>;
    expect(() => checkSettings(good)).not.toThrow();
    expect(() => checkSettings(JSON.parse(file(plan(), "claude.json").body))).not.toThrow();
    // The sandbox keys are typed to the one value each may have (AM-18): never an escape.
    const keys = sandboxKeys("linux", "/fin/server.sock")!;
    expect(() => checkSettings({ ...good, sandbox: keys })).not.toThrow();
    for (const bad of [{ ...keys, allowUnsandboxedCommands: true }, { ...keys, autoAllowBashIfSandboxed: true }, { ...keys, failIfUnavailable: true }, { ...keys, excludedCommands: ["curl"] }, { ...keys, enabled: false }, { ...keys, network: { allowAllUnixSockets: true } }, { ...keys, network: { allowLocalBinding: true } }]) {
      expect(caught(() => checkSettings({ ...good, sandbox: bad })).code).toBe("INTERNAL");
    }
    const bad = { ...good, permissions: { ...(good.permissions as object), blockWritesOutsideWorkingDirectories: "yes" } };
    expect(caught(() => checkSettings(bad)).code).toBe("INTERNAL");
    // The keys the user's own configuration now decides are unknown to the schema: refused.
    for (const k of [{ disableAllHooks: true }, { autoMemoryEnabled: false }, { cleanupPeriodDays: 90 }, { attribution: { commit: "", pr: "" } }]) {
      expect(caught(() => checkSettings({ ...good, ...k })).code).toBe("INTERNAL");
    }
    expect(caught(() => checkSettings({ ...good, crossSessionInbound: "accept" })).code).toBe("INTERNAL");
    // The probe's canary (Decision 4) is a typed key too.
    expect(() => checkSettings({ ...good, outputStyle: "Explanatory" })).not.toThrow();
    expect(caught(() => checkSettings({ ...good, outputStyle: 1 })).code).toBe("INTERNAL");
    // `env` is exactly `{}`: a settings `env` would reach the CLI's tools past the sandbox's.
    expect(good.env).toEqual({});
    for (const env of [{ FOO: "1" }, { CLAUDE_CODE_OAUTH_TOKEN: "x" }, { "": "" }, { PATH: undefined }, [], null, "x"]) {
      expect(caught(() => checkSettings({ ...good, env })).code).toBe("INTERNAL");
    }
  });

  test("role_prompt_in_file_not_argv", () => {
    for (const os of ["linux", "win32"] as const) {
      const p = plan(os);
      expect(p.argv.join("\n")).not.toContain("ROLE-PROMPT-MARKER");
      expect(p.argv).not.toContain("--append-system-prompt");
      expect(p.argv).not.toContain("--system-prompt");
      const role = file(p, "role.md");
      expect(flag(p.argv, "--append-system-prompt-file")).toBe(role.path);
      expect(role.body).toBe(spec().system);
    }
  });

  test("no_budget_flag_on_plan_sign_in", () => {
    expect(plan("linux", {}, { planSignIn: true, remainingMoneyMicros: 5_000_000 }).argv).not.toContain("--max-budget-usd");
    expect(plan("linux", {}, { planSignIn: false, remainingMoneyMicros: null }).argv).not.toContain("--max-budget-usd");
  });

  test("max_budget_is_remaining_money", () => {
    const at = (micros: number) => {
      const argv = plan("linux", {}, { planSignIn: false, remainingMoneyMicros: micros }).argv;
      expect(argv.slice(-2)[0]).toBe("--max-budget-usd");
      return flag(argv, "--max-budget-usd");
    };
    expect(at(2_500_000)).toBe("2.5");
    expect(at(1_234_567)).toBe("1.234567");
    expect(at(1)).toBe("0.000001");
    // 2.1.321 drops a value <= 0 (`maxBudgetUsd>0`), which is no cap at all: a spent budget
    // (or a remainder that is no whole number of micros) refuses the launch instead.
    for (const spent of [0, -40, Number.NaN, 1.5, Number.POSITIVE_INFINITY, 2 ** 53]) {
      const e = caught(() => plan("linux", {}, { planSignIn: false, remainingMoneyMicros: spent }));
      expect(e.code).toBe("BUDGET_EXCEEDED");
    }
    // A plan sign-in has no backstop to set, so nothing to refuse here.
    expect(plan("linux", {}, { planSignIn: true, remainingMoneyMicros: 0 }).argv).not.toContain("--max-budget-usd");
    // Set on every (re)start to what is left then.
    const resumed = plan("linux", { providerRef: { kind: "claudeCode", id: UUID } }, { planSignIn: false, remainingMoneyMicros: 700_000 });
    expect(resumed.argv.slice(-3)).toEqual([`--resume=${UUID}`, "--max-budget-usd", "0.7"]);
  });

  describe("environment", () => {
    const parent = { PATH: "/usr/bin:/bin", HOME: "/home/u", LANG: "C.UTF-8", CLAUDE_CODE_OAUTH_TOKEN: "tok", ANTHROPIC_API_KEY: "k1", OPENAI_API_KEY: "k2" };
    const sessionOf = (root: string) => {
      const dirs = sessionDirs(root, SID, "linux");
      return { dirs, env: sessionEnv({ session, server: "/srv/data/run/fin.sock", projectDir: "/p", dirs, parent, platform: "linux" }) };
    };

    test("git_bash_path_admitted_to_cli_env: finisherd's own value only, an existing bash.exe (AM-14)", () => {
      const { env } = sessionOf(ROOT.linux);
      const dir = mkdtempSync(join(tmpdir(), "git-bash-"));
      const bash = join(dir, "bash.exe");
      writeFileSync(bash, "");
      const prev = process.env.CLAUDE_CODE_GIT_BASH_PATH;
      process.env.CLAUDE_CODE_GIT_BASH_PATH = bash;
      const check = (v: string) => assertSessionEnv({ ...env, CLAUDE_CODE_GIT_BASH_PATH: v }, session, { extra: harnessExtra("claudeCode"), expect: env, platform: "linux" });
      try {
        expect(harnessExtra("claudeCode")).toContain("CLAUDE_CODE_GIT_BASH_PATH");
        expect(harnessExtra("claudeCode")).not.toContain("FIN_CALL");
        expect(() => check(bash)).not.toThrow();
        for (const v of [join(dir, "other.exe"), join(dir, "missing", "bash.exe"), "bash.exe"]) expect(() => check(v), v).toThrow(/a wrong value/);
        delete process.env.CLAUDE_CODE_GIT_BASH_PATH;
        expect(() => check(bash)).toThrow(/a wrong value/);
      } finally {
        if (prev === undefined) delete process.env.CLAUDE_CODE_GIT_BASH_PATH;
        else process.env.CLAUDE_CODE_GIT_BASH_PATH = prev;
        rmSync(dir, { recursive: true, force: true });
      }
    });

    test("fin_call_refused_for_claude_code (review nit): no process of Finisher's runs a Claude Code call", () => {
      const { env } = sessionOf(ROOT.linux);
      for (const extra of [harnessExtra("claudeCode"), undefined]) {
        expect(() => assertSessionEnv({ ...env, FIN_CALL: "01CALL" }, session, { ...(extra === undefined ? {} : { extra }), expect: env, platform: "linux" })).toThrow(/outside the session's/);
      }
      // Codex and the fake keep theirs.
      const codex = { id: SID, harness: "codex" } as Session;
      const codexEnv = sessionEnv({ session: codex, server: "/srv/data/run/fin.sock", projectDir: "/p", dirs: sessionDirs(ROOT.linux, SID, "linux"), parent, platform: "linux" });
      expect(() => assertSessionEnv({ ...codexEnv, FIN_CALL: "01CALL" }, codex, { extra: harnessExtra("codex"), expect: codexEnv, platform: "linux" })).not.toThrow();
    });

    test("env_passes_assert_session_env", () => {
      const { dirs, env } = sessionOf(ROOT.linux);
      // The CLI temporary directory the sandbox derives from `TMPDIR` (#189): the check holds it to that.
      const cliTmp = cliTmpOfTmpdir(env.TMPDIR, { platform: "linux" })!;
      const p = launchPlan(session, spec({ env }), PROBE, "linux", ctx("linux", { cliTmp }));
      expect(Object.keys(p.env).sort()).toEqual(CLAUDE_CODE_ENV.filter((k) => k !== "CLAUDE_CODE_GIT_BASH_PATH").sort());
      expect(() => assertSessionEnv({ ...env, ...p.env, CLAUDE_CODE_TMPDIR: dirs.tmp }, session, { extra: harnessExtra("claudeCode"), platform: "linux" })).toThrow(/a wrong value/);
      // Plan 7D Task 19: telemetry, auto memory and `CLAUDE.md` are the user's choice.
      expect(p.env).toEqual({
        CLAUDE_CODE_TMPDIR: cliTmp,
        DISABLE_AUTOUPDATER: "1",
        CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: "1",
      });
      expect(() => assertSessionEnv({ ...env, ...p.env }, session, { extra: harnessExtra("claudeCode"), expect: env, platform: "linux" })).not.toThrow();
      // The session environment keeps `tmp/home` and an explicit shell (Finisher's shell
      // processes); a plan cannot move them, and the removed switches are refused.
      expect([env.HOME, env.SHELL]).toEqual([dirs.home, sessionShell()]);
      expect(() => assertSessionEnv({ ...env, ...p.env, HOME: "/home/u" }, session, { extra: harnessExtra("claudeCode"), platform: "linux" })).toThrow(/not the session's own path/);
      expect(() => assertSessionEnv({ ...env, ...p.env, SHELL: "/usr/bin/zsh" }, session, { extra: harnessExtra("claudeCode"), platform: "linux" })).toThrow(/not a session shell/);
      for (const k of ["CLAUDE_CODE_DISABLE_CLAUDE_MDS", "CLAUDE_CODE_DISABLE_AUTO_MEMORY", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "BASH_DEFAULT_TIMEOUT_MS"]) {
        expect(() => assertSessionEnv({ ...env, ...p.env, [k]: "1" }, session, { extra: harnessExtra("claudeCode"), platform: "linux" }), k).toThrow(/the session environment is wrong/);
      }
      // The CLI process alone (`cliEnv`, spec §8.6.1): `finisherd`'s `HOME` and `SHELL`, and
      // `CLAUDE_CONFIG_DIR` only as `finisherd` has it.
      const cli = cliEnv("claudeCode", "linux", { ...parent, SHELL: "/usr/bin/zsh" });
      expect(cli).toEqual({ HOME: "/home/u", SHELL: "/usr/bin/zsh" });
      expect(() => assertSessionEnv({ ...env, ...p.env, ...cli }, session, { extra: harnessExtra("claudeCode"), expect: env, cli, platform: "linux" })).not.toThrow();
      expect(() => assertSessionEnv({ ...env, ...p.env, ...cli, CLAUDE_CONFIG_DIR: "/x" }, session, { extra: harnessExtra("claudeCode"), cli, platform: "linux" })).toThrow(/CLI home variable/);
      // Windows: the same names, and `CLAUDE_CODE_GIT_BASH_PATH` only as `finisherd` has it (AM-14).
      const prev = process.env.CLAUDE_CODE_GIT_BASH_PATH;
      delete process.env.CLAUDE_CODE_GIT_BASH_PATH;
      const win = plan("win32");
      if (prev !== undefined) process.env.CLAUDE_CODE_GIT_BASH_PATH = prev;
      expect(Object.keys(win.env).sort()).toEqual(CLAUDE_CODE_ENV.filter((k) => k !== "CLAUDE_CODE_GIT_BASH_PATH").sort());
      expect(win.env.CLAUDE_CODE_TMPDIR).toBe(CLI_TMP.win32);
      expect(win.env).not.toHaveProperty("CLAUDE_CODE_GIT_BASH_PATH");
      expect(win.env).not.toHaveProperty("CLAUDE_CODE_ENTRYPOINT");
    });

    test("env_never_has_secret_names", () => {
      const { env } = sessionOf(ROOT.linux);
      const p = launchPlan(session, spec({ env }), PROBE, "linux", ctx("linux"));
      const merged = { ...env, ...p.env };
      for (const k of ["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", ...NEVER_IN_SESSION]) expect(merged).not.toHaveProperty(k);
      expect(Object.keys(merged).filter((k) => /_API_KEY$|TOKEN/i.test(k))).toEqual([]);
      expect(JSON.stringify([p.argv, p.files, p.env])).not.toMatch(/tok|k1|k2/);
    });
  });

  test("session_uuid_is_lossless", () => {
    expect(sessionUuid(SID)).toBe(UUID);
    expect(sessionUlid(UUID)).toBe(SID);
    expect(sessionUlid(UUID.toUpperCase())).toBe(SID);
    const crockford = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    const ulid = fc
      .tuple(fc.constantFrom(..."01234567"), fc.array(fc.constantFrom(...crockford), { minLength: 25, maxLength: 25 }))
      .map(([h, t]) => h + t.join(""));
    fc.assert(
      fc.property(ulid, (u) => {
        const id = sessionUuid(u);
        expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
        expect(sessionUlid(id)).toBe(u);
      }),
      { numRuns: 1000 },
    );
    fc.assert(
      fc.property(fc.uuid(), (id) => {
        expect(sessionUuid(sessionUlid(id))).toBe(id.toLowerCase());
      }),
      { numRuns: 500 },
    );
    expect(sessionUuid("00000000000000000000000000")).toBe("00000000-0000-0000-0000-000000000000");
    expect(sessionUuid("7ZZZZZZZZZZZZZZZZZZZZZZZZZ")).toBe("ffffffff-ffff-ffff-ffff-ffffffffffff");
    // Not a ULID (over 128 bits, a letter Crockford leaves out, the wrong length) or a UUID.
    for (const bad of ["8ZZZZZZZZZZZZZZZZZZZZZZZZZ", "01JC8Z5Q3M4N6P7R8S9T0VWXYU", "01JC8Z5Q3M", ""]) expect(caught(() => sessionUuid(bad)).code).toBe("INVALID_REQUEST");
    for (const bad of ["019311f2dc74254d63e1194e81be77df", "019311f2-dc74-254d-63e1-194e81be77dg", ""]) expect(caught(() => sessionUlid(bad)).code).toBe("INVALID_REQUEST");
  });

  test("resume_uses_equals_form", () => {
    const p = plan("linux", { providerRef: { kind: "claudeCode", id: UUID } });
    expect(p.argv).toEqual(golden("linux", EDITOR_TOOLS, { tail: [`--resume=${UUID}`] }));
    expect(plan("linux", { providerRef: { kind: "claudeCode", id: UUID } }, MANUAL).argv).toEqual(golden("linux", EDITOR_TOOLS, { tail: [`--resume=${UUID}`], mode: "manual" }));
    expect(p.argv).not.toContain("--resume");
    expect(p.argv).not.toContain("--session-id");
    // A reference that is not this session's Claude Code session never resumes another one.
    expect(caught(() => plan("linux", { providerRef: { kind: "claudeCode", id: sessionUuid("01JC8Z5Q3M4N6P7R8S9T0VWXY0") } })).code).toBe("PROVIDER_PROTOCOL");
    expect(caught(() => plan("linux", { providerRef: { kind: "codex", id: UUID } })).code).toBe("PROVIDER_PROTOCOL");
  });

  test("mcp_fallback_argv", () => {
    // Decision 10: the documented MCP prompt tool, served by the same `finisher` SDK server.
    const p = plan("linux", {}, {}, { permissionPath: "mcp" });
    expect(p.argv).toEqual(golden("linux", EDITOR_TOOLS, { prompt: "mcp__finisher__approve" }));
    expect(p.argv).not.toContain("stdio");
    expect(p.mcpTools).toEqual(["mcp__finisher__approve"]);
    expect(JSON.parse(file(p, "mcp.json").body)).toEqual({ mcpServers: { finisher: { type: "sdk", name: "finisher" } } });
    // The prompt tool itself never asks (it is how asking happens).
    expect(file(p, "claude.json").body).not.toContain("mcp__finisher__approve");
    const win = plan("win32", {}, MANUAL, { permissionPath: "mcp", restricted: true });
    expect(win.argv).toEqual(golden("win32", EDITOR_TOOLS, { prompt: "mcp__finisher__approve", restricted: true, mode: "manual" }));
    expect(win.mcpTools).toEqual(["mcp__finisher__approve"]);
    expect(ask(win)).not.toContain("mcp__finisher__approve");
  });
});

describe("Claude Code's own Bash sandbox (AM-18, owner Q-B and Q-W)", () => {
  const AVAILABLE = { enabled: true } as const;
  const sandboxed = (os: Os, finServer: string) => instanceSandbox({ setting: true, os, underProfile: false, probe: { ...AVAILABLE, proof: "pass", canary: true }, finServer });

  test("bash_sandbox_keys_written_by_default", () => {
    for (const os of ["linux", "darwin"] as const) {
      const sb = sandboxed(os, "/srv/data/run/fin.sock");
      const p = plan(os, {}, { ...(sb.keys === undefined ? {} : { sandbox: sb.keys }) });
      expect(settingsOf(p).sandbox).toMatchObject({ enabled: true });
      expect(sb.state).toBe("on");
    }
  });

  test("bash_sandbox_off_by_setting", () => {
    const sb = instanceSandbox({ setting: false, os: "linux", underProfile: false, probe: { ...AVAILABLE, proof: "pass", canary: true } });
    expect(sb).toEqual({ state: "off", reason: "setting" });
    expect(settingsOf(plan("linux")).sandbox).toBeUndefined();
    expect(unconfinedBash(sb)).toBe(true);
  });

  test("bash_sandbox_allows_fin_server", () => {
    // Only the reach `fin` needs (#296, owner Q2): the agent listener's one host:port (through
    // the sandbox's proxy), the socket by name on macOS, and never every Unix socket on Linux.
    // Local binding pinned off (review B3).
    expect(sandboxKeys("linux", "tcp:127.0.0.1:4711")?.network).toEqual({ allowLocalBinding: false, allowedDomains: ["127.0.0.1:4711"] });
    expect(sandboxKeys("darwin", "tcp:127.0.0.1:4711")?.network).toEqual({ allowLocalBinding: false, allowedDomains: ["127.0.0.1:4711"] });
    expect(sandboxKeys("darwin", "/Users/x/run/fin.sock")?.network).toEqual({ allowLocalBinding: false, allowUnixSockets: ["/Users/x/run/fin.sock"] });
    expect(sandboxKeys("linux", "/srv/run/fin.sock")?.network).toEqual({ allowLocalBinding: false });
    for (const os of ["linux", "darwin"] as const) {
      for (const server of ["tcp:127.0.0.1:4711", "/x.sock"]) expect(JSON.stringify(sandboxKeys(os, server))).not.toMatch(/allowAllUnixSockets|"allowLocalBinding":true/);
    }
  });

  test("bash_sandbox_escape_disabled", () => {
    for (const os of ["linux", "darwin"] as const) {
      const keys = sandboxKeys(os, "/x.sock")!;
      expect(keys).toMatchObject({ enabled: true, allowUnsandboxedCommands: false, autoAllowBashIfSandboxed: false });
      expect(Object.keys(keys)).not.toContain("excludedCommands");
    }
  });

  test("bash_sandbox_on_needs_probe_proof", () => {
    // The setting on and the sandbox starting is not enough: only a recorded proof says "on".
    for (const probe of [AVAILABLE, { enabled: true, reason: "x" }] as const) {
      const sb = instanceSandbox({ setting: true, os: "linux", underProfile: false, probe, finServer: "/x.sock" });
      expect(sb.state).toBe("unavailable");
      expect(sb.reason).toBe("unproven");
      // The keys still confine where it starts; the instance does not claim it.
      expect(sb.keys?.enabled).toBe(true);
    }
    expect(instanceSandbox({ setting: true, os: "linux", underProfile: false }).state).toBe("unavailable");
  });

  test("bash_sandbox_proof_verdicts_name_what_happened (#296)", () => {
    const of = (proof: "refused" | "unreached") => instanceSandbox({ setting: true, os: "darwin", underProfile: false, probe: { ...AVAILABLE, proof }, finServer: "/x.sock" });
    // macOS: a failed apply refuses Bash (it never runs unconfined); confined but `fin` cut off.
    expect([of("refused").state, of("refused").reason, unconfinedBash(of("refused"))]).toEqual(["unavailable", "bashRefused", false]);
    expect([of("unreached").state, of("unreached").reason, unconfinedBash(of("unreached"))]).toEqual(["unavailable", "finUnreachable", false]);
    expect(instanceSandbox({ setting: true, os: "linux", underProfile: false, probe: { ...AVAILABLE, proof: "pass", canary: true }, finServer: "tcp:127.0.0.1:9" }).state).toBe("on");
  });

  test("bash_sandbox_silent_fallback_detected", () => {
    // The proof's outside write went through: the sandbox fell back to running unsandboxed.
    const sb = instanceSandbox({ setting: true, os: "linux", underProfile: false, probe: { ...AVAILABLE, proof: "fail" }, finServer: "/x.sock" });
    expect([sb.state, sb.reason]).toEqual(["unavailable", "silentFallback"]);
    expect(unconfinedBash(sb)).toBe(true);
  });

  test("bash_sandbox_start_error_detected", () => {
    // `sandbox status` (2.1.322's shape, as run on the Linux VM): dependencies missing.
    const line = JSON.stringify({ statusVersion: 3, enabled: false, unavailableReason: "sandbox is enabled but dependencies are missing: socat not installed" });
    const probe = parseSandboxStatus(`${line}\n`);
    expect(probe).toEqual({ enabled: false, reason: "sandbox is enabled but dependencies are missing: socat not installed" });
    const sb = instanceSandbox({ setting: true, os: "linux", underProfile: false, probe });
    // No keys: a sandbox that cannot start runs Bash unconfined on Linux (#296), so they would claim nothing.
    expect(sb).toEqual({ state: "unavailable", reason: "notStarting", detail: probe.reason });
    expect(parseSandboxStatus("error: unknown command 'sandbox'")).toEqual({ enabled: false, reason: "noStatus" });
    expect(parseSandboxStatus(JSON.stringify({ enabled: true, unavailableReason: null }))).toEqual({ enabled: true });
  });

  test("windows_writes_no_sandbox_keys", () => {
    expect(sandboxKeys("win32", "\\\\.\\pipe\\fin")).toBeUndefined();
    const sb = instanceSandbox({ setting: true, os: "win32", underProfile: false, probe: { ...AVAILABLE, proof: "pass", canary: true } });
    expect(sb.keys).toBeUndefined();
    expect(settingsOf(plan("win32")).sandbox).toBeUndefined();
  });

  test("windows_bash_sandbox_unavailable_notice_and_residual", () => {
    const sb = instanceSandbox({ setting: true, os: "win32", underProfile: false });
    expect(sandboxNotice(sb)).toEqual({ type: "notice", name: "bashSandbox", details: { harness: "claudeCode", state: "unavailable", reason: "windows", unconfined: true, residual: "am-qb-bash-unconfined" } });
  });

  test("windows_cli_runs_direct", async () => {
    // Q-W: on Windows the CLI's home is never granted (O10), so its session sandbox opens
    // `direct` whatever `READY` says (`sandbox.ts`): no Finisher profile around the CLI.
    const same = async (p: string) => p;
    const win = await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\x", HOME: "C:\\Users\\x" }, same, "C:\\w");
    expect(win?.unconfinable).toBe("O10");
    const set = await resolveCliHome("claudeCode", "win32", { USERPROFILE: "C:\\Users\\x", CLAUDE_CONFIG_DIR: "C:\\cc" }, same, "C:\\w");
    expect(set?.unconfinable).toBe("O10");
  });

  test("under_finishers_profile_no_keys (#259)", () => {
    // The CLI process under Finisher's launcher (`CLAUDE_CONFIG_DIR` on Linux): its profile
    // confines `Bash`, and its seccomp filter refuses what Claude Code's sandbox needs.
    const sb = instanceSandbox({ setting: true, os: "linux", underProfile: true, probe: { ...AVAILABLE, proof: "pass", canary: true } });
    expect(sb).toEqual({ state: "unavailable", reason: "finisherProfile" });
    expect(unconfinedBash(sb)).toBe(false);
  });

  test("fail_if_unavailable_never_passed", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      for (const c of [{}, MANUAL]) {
        const keys = sandboxKeys(os, "/x.sock");
        const p = plan(os, {}, { ...c, ...(keys === undefined ? {} : { sandbox: keys }) });
        expect(JSON.stringify(p)).not.toContain("failIfUnavailable");
      }
    }
  });

  test("git_bash_path_reaches_the_cli_on_windows_only", () => {
    const prev = process.env.CLAUDE_CODE_GIT_BASH_PATH;
    process.env.CLAUDE_CODE_GIT_BASH_PATH = "C:\\Git\\bin\\bash.exe";
    try {
      expect(plan("win32").env.CLAUDE_CODE_GIT_BASH_PATH).toBe("C:\\Git\\bin\\bash.exe");
      expect(plan("linux").env.CLAUDE_CODE_GIT_BASH_PATH).toBeUndefined();
    } finally {
      if (prev === undefined) delete process.env.CLAUDE_CODE_GIT_BASH_PATH;
      else process.env.CLAUDE_CODE_GIT_BASH_PATH = prev;
    }
  });
});

describe("the session's allow-set across a resume", () => {
  let dir: string;
  let control: ControlStore;
  let store: AgentStore;
  const cleanups: (() => Promise<void>)[] = [];
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "claude-launch-store-"));
    const clock = manualClock(Date.now());
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    store = new AgentStore(control, dir, clock, systemIds(clock));
  });
  afterEach(async () => {
    for (const c of cleanups.splice(0)) await c();
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const fixture = (name: string): FakeScript =>
    JSON.parse(readFileSync(new URL(`./fixtures/fake-scripts/${name}.json`, import.meta.url), "utf8")) as FakeScript;
  async function until(f: () => boolean, what: string): Promise<void> {
    const t0 = Date.now();
    while (!f()) {
      if (Date.now() - t0 > 5000) throw new Error(`timed out waiting for ${what}`);
      await new Promise((r) => setTimeout(r, 5));
    }
  }

  test("tools_survive_resume", async () => {
    const adapter = FakeAdapter([fixture("crash-late"), fixture("simple")]);
    const tools = ["Read", "Bash", "fin"];
    const h = makeRuntime({ store, control }, adapter, { tools: {}, planner: planner({ tools }) });
    cleanups.push(() => h.runtime.close());
    await h.runtime.boot();
    const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", prompt: "trim" }, PEOPLE, META));
    expect(store.tools(s.id)).toEqual(tools);
    await until(() => store.get(s.id)!.status === "interrupted", "interrupted");
    await Effect.runPromise(h.runtime.resume(s.id, PEOPLE, "again"));
    await until(() => store.get(s.id)!.status === "idle", "idle");
    expect(adapter.log.opened.map((o) => o.spec.tools)).toEqual([tools, tools]);
    // Read back from `sessions.tools` by a fresh store over the same database (a restart).
    const again = new AgentStore(control, dir, manualClock(Date.now()), systemIds(manualClock(Date.now())));
    expect(again.tools(s.id)).toEqual(tools);
    const ref = { kind: "claudeCode", id: sessionUuid(SID) };
    const resumed = launchPlan(session, spec({ tools: again.tools(s.id)!, providerRef: ref }), PROBE, "linux", ctx("linux"));
    expect(flag(resumed.argv, "--tools")).toBe("Read,Bash,Skill");
    expect(resumed.mcpTools).toEqual([]);
    expect(resumed.argv).toContain(`--resume=${UUID}`);
    // A session that recorded no allow-set reads back null, and its spec carries none.
    const bare = await store.createSession({
      id: "01JC8Z5Q3M4N6P7R8S9T0VWXY1",
      projectId: "P1",
      harness: "fake",
      provider: "local",
      model: "fake",
      weights: "unknown",
      role: "critic",
      mode: "plan",
      base: { branch: "main", seq: 1 },
      budget: {},
      createdBy: { principal: { kind: "local", id: "local" } },
    });
    expect(store.tools(bare.id)).toBeNull();
  });
});
