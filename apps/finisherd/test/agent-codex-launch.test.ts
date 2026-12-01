// The Codex launch plan (plan 7E Task 7, reworked by Task 9R and Task 9S; Decisions 4–7, 9, 19,
// 21 as amended 2026-11-14 and by the owner decision D2b of 2026-11-16): the `app-server` argv
// per OS and mode on the user's own Codex home, every `true` row of the pinned `features.txt`
// classified in `FEATURE_POLICY` (`off`, `default`, `role`, `reviewer`) and disabled as the role
// and mode say, `--strict-config` on the probe only, the session environment held to the sandbox
// contract, `thread/start` and `thread/resume` per mode (AM-8) from the generated protocol types,
// the role's allow-set mapped to Codex's tools, no dynamic tool, and AM-8's fallback.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import {
  APP_SERVER_ENV,
  appServerArgs,
  type CodexLaunch,
  type CodexMode,
  codexLaunch,
  DETECT_CONFIG,
  DETECT_FEATURES,
  pinnedFeatures,
  codexPinFacts,
  codexTools,
  disabledFeatures,
  FEATURE_POLICY,
  threadResumeParams,
  tomlString,
  tomlTable,
} from "../src/agent/codex/launch.ts";
import { probeLaunch } from "../src/agent/codex/probe.ts";
import { checkThread } from "../src/agent/codex/probe-check.ts";
import type { CodexProbe } from "../src/agent/codex/probe-types.ts";
import { ThreadResumeParams, ThreadStartParams } from "../src/agent/codex/generated/protocol.ts";
import { assertSessionEnv, harnessExtra, hostEnv, sessionEnv, sessionShell } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";

type Os = "linux" | "darwin" | "win32";

const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const EDITOR = ["fin", "workspace_read", "workspace_write", "workspace_list", "Read", "Write", "Grep", "Edit", "Bash", "Glob"];
const CRITIC = ["fin", "workspace_read", "workspace_list", "Read", "Grep", "Glob"];
const ROOT: Record<Os, string> = { linux: "/srv/data/agents", darwin: "/Users/x/data/agents", win32: "C:\\data\\agents" };
const BIN: Record<Os, string> = { linux: "/opt/fin/codex/linux-x64/codex", darwin: "/opt/fin/codex/darwin-arm64/codex", win32: "C:\\fin\\codex\\win32-x64\\codex.exe" };
const PROJECT: Record<Os, string> = { linux: "/p/P", darwin: "/Users/x/P", win32: "C:\\p\\P" };
const CWD: Record<Os, string> = { linux: `/p/P/workspace/${SID}`, darwin: `/Users/x/P/workspace/${SID}`, win32: `C:\\p\\P\\workspace\\${SID}` };
const PARENT: Record<Os, NodeJS.ProcessEnv> = {
  linux: { PATH: "/usr/bin:/bin", LANG: "C.UTF-8", HOME: "/home/u", SHELL: "/bin/zsh" },
  darwin: { PATH: "/usr/bin:/bin", LANG: "en_US.UTF-8", HOME: "/Users/u", SHELL: "/bin/zsh" },
  win32: { Path: "C:\\Windows\\System32", USERPROFILE: "C:\\Users\\u", SystemRoot: "C:\\Windows" },
};
const PROMPT = "You are Finisher's editor. ROLE-PROMPT-MARKER \"quoted\" and\nmultiline";
const MODEL = "gpt-6.1-sol";

const session = { id: SID, harness: "codex" } as Session;
const PROBE: CodexProbe = { version: "0.167.0", mode: "auto", finServer: "socket", sandbox: "direct", codexSandbox: "ok", models: [{ id: MODEL, displayName: "GPT-6.1 Sol", isDefault: true }] };
const COMMITTED = readFileSync(new URL("../../../vendor/codex/0.167.0/features.txt", import.meta.url), "utf8");

const dirs = (os: Os) => sessionDirs(ROOT[os], SID, os);
const envOf = (os: Os) =>
  sessionEnv({ session, server: os === "win32" ? "\\\\.\\pipe\\finisher" : "/run/fin.sock", projectDir: PROJECT[os], dirs: dirs(os), parent: PARENT[os], platform: os });
const spec = (over: Partial<SessionSpec> = {}, os: Os = "linux"): SessionSpec => ({
  sessionId: SID,
  projectId: "P1",
  model: MODEL,
  role: "editor",
  mode: "draft",
  system: PROMPT,
  cwd: CWD[os],
  env: envOf(os),
  providerRef: null,
  tools: EDITOR,
  ...over,
});
const launch = (os: Os = "linux", s: Partial<SessionSpec> = {}, p: Partial<CodexProbe> = {}, features?: string, mode: CodexMode = "auto"): CodexLaunch =>
  codexLaunch(session, spec(s, os), { ...PROBE, mode, finServer: os === "win32" ? "pipe" : "socket", ...p }, os, { binary: BIN[os], mode, ...(features === undefined ? {} : { features }) });
const manual = (os: Os = "linux", s: Partial<SessionSpec> = {}, p: Partial<CodexProbe> = {}) => launch(os, s, p, undefined, "manual");
const caught = (f: () => unknown): FinError => {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a failure");
};
/** `-c` values, in order. */
const overrides = (argv: readonly string[]) => argv.flatMap((a, i) => (argv[i - 1] === "-c" ? [a] : []));
const disables = (argv: readonly string[]) => argv.flatMap((a, i) => (argv[i - 1] === "--disable" ? [a] : []));
/** The `true` rows of a `features.txt`. */
const defaultOn = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim().split(/\s+/))
    .filter((r) => r.length >= 3 && r.at(-1) === "true")
    .map((r) => r[0]!);
/** The default-on rows `FEATURE_POLICY` does not classify. */
const unclassified = (text: string) => defaultOn(text).filter((f) => !Object.hasOwn(FEATURE_POLICY, f));

/**
 * The 0.167.0 pin's default-on rows Finisher always switches off (`features.txt` order):
 * Decision 6's `off` rows as amended by Task 9S, spelled out here (not read from
 * `FEATURE_POLICY`), with the rows owner question O9 leaves open built `off`.
 */
const OFF_0167 = [
  "api_key_cyber_access_programs",
  "auth_elicitation",
  "bedrock_setup_wizard",
  "browser_annotation_api",
  "browser_use",
  "browser_use_external",
  "browser_use_full_cdp_access",
  "cli_daybreak",
  "computer_use",
  "daemon_auto_start",
  "fast_mode",
  "goals",
  "image_generation",
  "in_app_browser",
  "in_app_chat",
  "in_app_dictation",
  "in_app_local_automation",
  "in_app_updates",
  "in_app_voice",
  "instant_interrupt",
  "mentions_v2",
  "multi_agent",
  "prediction_preserve_parent_tools",
  "skill_mcp_dependency_install",
  "sleep_tool",
  "ultrafast_mode",
  "view_image",
  "workspace_dependencies",
];

/**
 * Codex's own shell and its snapshot (AM-9), and the code-mode host every 0.167.0 model runs its
 * tools through (`tool_mode: code_mode_only`; the first validation run, #831): on for a role that
 * runs commands, else off.
 */
const ROLE_0167 = ["code_mode_host", "code_mode_interrupt", "shell_snapshot", "shell_tool", "unified_exec", "unified_exec_tty", "write_stdin_approval"];
/** The code-mode rows a command role has forced on with `-c` (#831). */
const CODE_MODE = ["code_mode_host", "code_mode_interrupt"];
/** The guardian's rows (AM-10): on in auto mode, off in manual mode. */
const REVIEWER_0167 = ["guardian_approval", "guardian_reuse_parent_compaction"];
/** `--disable`d for a role and mode, in `features.txt` order. */
const offFor = (commands: boolean, mode: CodexMode) => {
  const off = new Set([...OFF_0167, ...(commands ? [] : ROLE_0167), ...(mode === "manual" ? REVIEWER_0167 : [])]);
  return defaultOn(COMMITTED).filter((f) => off.has(f));
};

/** The default-on rows the user's configuration (or Codex's default) decides: never `--disable`d. */
const DEFAULT_0167 = [
  "hooks",
  "plugins",
  "apps",
  "remote_plugin",
  "plugin_discovery_prefetch",
  "plugin_sharing",
  "skill_search",
  "mcp_oauth_refresh_coordination",
  "tool_call_mcp_elicitation",
  "tool_suggest",
  "incremental_tools",
  "deferred_tool_world_state",
  "enable_request_compression",
  "unbounded_connection_retries",
  "system_proxy_fallback",
  "compaction_image_budget",
  "reasoning_effort_override",
  "collaboration_modes",
  "realtime_conversation",
  "resize_all_images",
  "terminal_resize_reflow",
  "tool_search_always_defer_mcp_tools",
  "tui_app_server",
  "worktrees",
  "item_ids",
  "sqlite",
  "steer",
  "api_key_model_discovery",
  "content_item_kinds",
];

/** `shell_environment_policy.set` as TOML: the session environment, keys sorted. */
const tomlSet = (env: Readonly<Record<string, string>>) =>
  `shell_environment_policy.set={${Object.keys(env)
    .sort()
    .map((k) => `${k}=${JSON.stringify(env[k])}`)
    .join(", ")}}`;

function golden(os: Os, web: "disabled" | "live" = "disabled", mode: CodexMode = "auto", commands = true): string[] {
  return [
    BIN[os],
    "app-server",
    "--listen",
    "stdio://",
    ...["-c", "check_for_update_on_startup=false"],
    ...["-c", "project_doc_max_bytes=0"],
    ...["-c", `web_search="${web}"`],
    ...["-c", 'shell_environment_policy.inherit="none"'],
    ...["-c", tomlSet(envOf(os))],
    ...["-c", "agents.enabled=false"],
    ...(commands ? ["-c", "features.code_mode_host=true", "-c", "features.code_mode_interrupt=true"] : []),
    ...(commands && mode === "manual" ? ["-c", "features.write_stdin_approval=true"] : []),
    ...offFor(commands, mode).flatMap((f) => ["--disable", f]),
  ];
}

describe("Codex launch plan", () => {
  test.each(["linux", "darwin", "win32"] as const)("argv_matches_decision_4 (%s)", (os) => {
    // Auto mode (AM-8, AM-9, AM-10): a command role keeps Codex's shell, its snapshot and the guardian.
    const l = launch(os);
    expect(l.argv).toEqual(golden(os));
    expect(l.disabledFeatures).toEqual(OFF_0167);
    expect(l.mode).toBe("auto");
    for (const f of [...ROLE_0167, ...REVIEWER_0167]) expect(disables(l.argv), f).not.toContain(f);
    // Manual mode: the guardian's rows are disabled, the shell stays the role's.
    const m = manual(os);
    expect(m.argv).toEqual(golden(os, "disabled", "manual"));
    expect(m.mode).toBe("manual");
    expect(disables(m.argv)).toEqual(expect.arrayContaining(["guardian_approval", "guardian_reuse_parent_compaction"]));
    for (const f of ROLE_0167) expect(disables(m.argv), f).not.toContain(f);
    // The role prompt travels over the protocol only (Decision 4, spec §4.6): no argv, no file.
    const prompt = l.argv.filter((a) => a.includes("ROLE-PROMPT-MARKER") || a.includes("Finisher's editor"));
    expect(prompt).toEqual([]);
    // A session runs on the user's own `config.toml`, which may hold keys the pin does not know:
    // `--strict-config` is the probe's only (Decision 4 as amended).
    expect(l.argv).not.toContain("--strict-config");
    // Removed by the 2026-11-14 decision: the user's own settings apply.
    for (const k of ["cli_auth_credentials_store", "project_doc_fallback_filenames", "analytics.enabled", "history.persistence", "skills.bundled.enabled", "mcp_servers"]) {
      expect(overrides(l.argv).some((c) => c.startsWith(`${k}=`)), k).toBe(false);
    }
    // No `--dangerously-*`, no `--enable`, no `--profile`, no `--config` file.
    expect(l.argv.some((a) => /^--(dangerously|enable|profile|yolo|full-auto)/.test(a))).toBe(false);
  });

  test("role_without_commands_disables_shell_and_snapshot", () => {
    for (const mode of ["auto", "manual"] as const) {
      for (const tools of [["Read", "Edit", "Write"], [], ["WebSearch"]]) {
        const l = launch("linux", { tools }, {}, undefined, mode);
        expect(l.tools.commands).toBe(false);
        expect(disables(l.argv)).toEqual(offFor(false, mode));
        for (const f of ROLE_0167) expect(disables(l.argv), f).toContain(f);
      }
    }
  });

  test("shell_snapshot_on_for_command_roles", () => {
    // Q5(b), owner, 2026-11-18: the snapshot as in the plain CLI, for a role that runs commands.
    for (const mode of ["auto", "manual"] as const) {
      for (const tools of [["fin"], ["Bash"], EDITOR, CRITIC]) {
        const l = launch("linux", { tools }, {}, undefined, mode);
        expect(l.tools.commands).toBe(true);
        expect(disables(l.argv)).not.toContain("shell_snapshot");
        expect(disables(l.argv)).not.toContain("shell_tool");
      }
    }
  });

  test("manual_command_role_forces_write_stdin_approval", () => {
    // Gitea #480: in manual mode the backstop kills a stdin write no callback allowed, so a user's
    // `[features] write_stdin_approval = false` must not stop Codex asking: `-c` (sessionFlags)
    // forces it on for a command role there, and the probe reads it back (`enabledFeatures`).
    const FORCED = "features.write_stdin_approval=true";
    for (const tools of [["fin"], ["Bash"], EDITOR, CRITIC]) {
      const m = launch("linux", { tools }, {}, undefined, "manual");
      expect(overrides(m.argv), tools.join(",")).toContain(FORCED);
      expect(m.enabledFeatures).toEqual([...CODE_MODE, "write_stdin_approval"]);
      expect(disables(m.argv)).not.toContain("write_stdin_approval");
      // Auto mode leaves it to the user or Codex (the guardian's, never judged by the backstop).
      const a = launch("linux", { tools }, {}, undefined, "auto");
      expect(overrides(a.argv), tools.join(",")).not.toContain(FORCED);
      expect(a.enabledFeatures).toEqual(CODE_MODE);
    }
    // A role without commands has the row `--disable`d in both modes, never forced on.
    for (const mode of ["auto", "manual"] as const) {
      const l = launch("linux", { tools: ["Read", "Edit"] }, {}, undefined, mode);
      expect(overrides(l.argv).some((c) => c.startsWith("features.")), mode).toBe(false);
      expect(l.enabledFeatures).toEqual([]);
      expect(disables(l.argv)).toContain("write_stdin_approval");
    }
  });

  test("command_role_forces_code_mode_on_over_user_config", () => {
    // #831: every 0.167.0 model is `code_mode_only`; a user's `[features] code_mode_host = false`
    // (or `code_mode_interrupt = false`) sits below `-c` (sessionFlags) and must not leave the
    // session with no tools. Not `--disable`ing them is not enough: both are forced on, in both
    // modes, and the probe reads each back (`enabledFeatures`).
    for (const mode of ["auto", "manual"] as const) {
      for (const tools of [["fin"], ["Bash"], EDITOR, CRITIC]) {
        const l = launch("linux", { tools }, {}, undefined, mode);
        for (const f of CODE_MODE) {
          expect(overrides(l.argv), `${mode} ${tools.join(",")} ${f}`).toContain(`features.${f}=true`);
          expect(l.enabledFeatures).toContain(f);
          expect(disables(l.argv)).not.toContain(f);
        }
      }
      // A role without commands keeps the explicit disable and forces nothing on.
      const n = launch("linux", { tools: ["Read", "Edit"] }, {}, undefined, mode);
      for (const f of CODE_MODE) {
        expect(disables(n.argv)).toContain(f);
        expect(overrides(n.argv)).not.toContain(`features.${f}=true`);
      }
      expect(n.enabledFeatures).toEqual([]);
    }
  });

  test("every_feature_row_is_classified", () => {
    // Every `true` row of the committed `features.txt` is classified, and nothing else is.
    expect(unclassified(COMMITTED)).toEqual([]);
    expect(Object.keys(FEATURE_POLICY).sort()).toEqual(defaultOn(COMMITTED).sort());
    expect(new Set([...OFF_0167, ...ROLE_0167, ...REVIEWER_0167, ...DEFAULT_0167])).toEqual(new Set(defaultOn(COMMITTED)));
    // The four values, each row where Task 9S puts it.
    for (const f of DEFAULT_0167) expect(FEATURE_POLICY[f], f).toBe("default");
    for (const f of OFF_0167) expect(FEATURE_POLICY[f], f).toBe("off");
    for (const f of ROLE_0167) expect(FEATURE_POLICY[f], f).toBe("role");
    for (const f of REVIEWER_0167) expect(FEATURE_POLICY[f], f).toBe("reviewer");
    expect(new Set(Object.values(FEATURE_POLICY))).toEqual(new Set(["off", "default", "role", "reviewer"]));
    // Each role and mode disables exactly its rows, in the file's order.
    for (const commands of [true, false]) {
      for (const mode of ["auto", "manual"] as const) expect(disabledFeatures(COMMITTED, { commands, mode }), `${commands} ${mode}`).toEqual(offFor(commands, mode));
    }
    // Finisher's design, whatever the user configures: subagents, a skill's MCP install.
    const l = launch();
    for (const f of ["multi_agent", "skill_mcp_dependency_install"]) expect(disables(l.argv), f).toContain(f);
    // A command role keeps the code-mode host its model's only tool (`exec`) runs in (#831).
    for (const f of ["code_mode_host", "code_mode_interrupt"]) expect(disables(l.argv), f).not.toContain(f);
    // The user's extensions load (accepted trade-offs, spec §8.6.4).
    for (const f of ["hooks", "plugins", "apps", "skill_search"]) expect(disables(l.argv), f).not.toContain(f);
    // A row a re-pin turns on that the table lacks is no launch: decided at the re-pin, never by default.
    const planted = `${COMMITTED}brand_new_default                        stable             true\n`;
    expect(unclassified(planted)).toEqual(["brand_new_default"]);
    const e = caught(() => launch("linux", {}, {}, planted));
    expect({ code: e.code, ...(e.details as object) }).toMatchObject({ code: "INTERNAL", feature: "brand_new_default" });
    const both = { commands: true, mode: "auto" } as const;
    expect(caught(() => disabledFeatures(`${COMMITTED}another_one   under development   true\n`, both)).code).toBe("INTERNAL");
    // A new row that is off by default needs no decision.
    expect(disabledFeatures(`${COMMITTED}quiet_one   under development   false\n`, both)).toEqual(OFF_0167);
    // A row that is neither true nor false is no feature list: fail closed.
    expect(caught(() => disabledFeatures(`${COMMITTED}garbled stable maybe\n`, both)).code).toBe("INTERNAL");
    expect(caught(() => disabledFeatures("", both)).code).toBe("INTERNAL");
  });

  test("no_dynamic_tools_declared", () => {
    // Codex runs its own shell (D2b): Finisher declares no dynamic tool, for any role or mode.
    for (const mode of ["auto", "manual"] as const) {
      for (const tools of [EDITOR, CRITIC, ["fin"], ["Bash"], [], ["Read"]]) {
        const l = launch("linux", { tools }, {}, undefined, mode);
        expect(l.startParams).not.toHaveProperty("dynamicTools");
        expect(JSON.stringify(l)).not.toMatch(/dynamicTools|"shell"/);
      }
    }
  });

  test("thread_params_per_mode", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const common = { cwd: CWD[os], model: MODEL, developerInstructions: PROMPT, ephemeral: false, serviceName: "finisher", config: {} };
      // AM-8 auto: the guardian reviews what the workspace sandbox does not permit.
      const a = launch(os);
      expect(a.startParams).toEqual({ ...common, sandbox: "workspace-write", approvalPolicy: "on-request", approvalsReviewer: "auto_review" });
      // AM-8 manual: read-only and `untrusted`, every request to a person.
      const m = manual(os);
      expect(m.startParams).toEqual({ ...common, sandbox: "read-only", approvalPolicy: "untrusted", approvalsReviewer: "user" });
      // The generated type takes them as they are (no key Codex does not know).
      for (const l of [a, m]) expect(Schema.decodeUnknownSync(ThreadStartParams)(l.startParams, { onExcessProperty: "error" })).toEqual(l.startParams);
    }
    // The cwd is the session's own workspace, nothing else.
    expect(caught(() => launch("linux", { cwd: "/p/P/workspace/OTHER" })).code).toBe("INTERNAL");
    expect(caught(() => launch("linux", { cwd: `/p/P/elsewhere/${SID}` })).code).toBe("INTERNAL");
    expect(caught(() => launch("linux", { cwd: `p/P/workspace/${SID}` })).code).toBe("INTERNAL");
    // A version other than the pin is refused.
    const v = caught(() => launch("linux", {}, { version: "0.166.0" }));
    expect(v.code).toBe("PROVIDER_VERSION");
    expect(v.details).toMatchObject({ harness: "codex", version: "0.166.0", pinned: "0.167.0" });
  });

  test("fallback_when_codex_sandbox_unavailable", () => {
    // AM-8's fallback where the probe found Codex's own sandbox cannot start, or blocks `fin`'s
    // server: full access with `untrusted` in both modes, so non-safe commands still reach the
    // guardian or a person. The argv is unchanged: the fallback is thread parameters only.
    for (const codexSandbox of ["unavailable", "blocksFin"] as const) {
      const a = launch("linux", {}, { codexSandbox });
      expect(a.startParams).toMatchObject({ sandbox: "danger-full-access", approvalPolicy: "untrusted", approvalsReviewer: "auto_review" });
      expect(a.argv).toEqual(launch("linux").argv);
      const m = manual("linux", {}, { codexSandbox });
      expect(m.startParams).toMatchObject({ sandbox: "danger-full-access", approvalPolicy: "untrusted", approvalsReviewer: "user" });
      expect(m.argv).toEqual(manual("linux").argv);
      for (const l of [a, m]) expect(Schema.decodeUnknownSync(ThreadStartParams)(l.startParams, { onExcessProperty: "error" })).toEqual(l.startParams);
    }
  });

  test("server_run_dir_never_writable", () => {
    // Review B1 (#292): `fin`'s socket folder (`<server-data>/run`, here `/run`) is never among
    // Codex's writable roots, in any mode or proof result: an unreviewed command could replace
    // `fin.sock` and impersonate the server. A socket `blocksFin` takes AM-8's fallback instead.
    for (const os of ["linux", "darwin"] as const) {
      for (const mode of ["auto", "manual"] as const) {
        for (const codexSandbox of ["ok", "unavailable", "blocksFin", "notProbed"] as const) {
          const l = launch(os, {}, { codexSandbox }, undefined, mode);
          const label = `${os} ${mode} ${codexSandbox}`;
          const flags = overrides(l.argv).filter((o) => !o.startsWith("shell_environment_policy.set="));
          expect(flags.filter((o) => o.startsWith("sandbox_workspace_write.")), label).toEqual([]);
          expect(flags.some((o) => o.includes("/run")), label).toBe(false);
          expect(JSON.stringify(l.startParams), label).not.toMatch(/writable_?[rR]oots|"\/run"/);
        }
      }
    }
    // Not even from a probe that claims the old socket-root re-run (a cache written before B1).
    const legacy = { codexSandbox: "ok", finSocketRoot: true } as unknown as Partial<CodexProbe>;
    expect(overrides(launch("linux", {}, legacy).argv).filter((o) => o.startsWith("sandbox_workspace_write."))).toEqual([]);
    expect(launch("linux", {}, { codexSandbox: "blocksFin" }).startParams).toMatchObject({ sandbox: "danger-full-access", approvalPolicy: "untrusted" });
  });

  test("probe_of_another_mode_or_server_refused", () => {
    // Review S4: a probe is per mode and per FIN_SERVER kind; a launch planned from another
    // mode's or another kind's proof is refused, never silently reused.
    const wrongMode = caught(() => launch("linux", {}, { mode: "manual" }));
    expect({ code: wrongMode.code, ...(wrongMode.details as object) }).toMatchObject({ code: "INTERNAL", probeMode: "manual", mode: "auto" });
    expect(caught(() => manual("linux", {}, { mode: "auto" })).code).toBe("INTERNAL");
    const wrongKind = caught(() => launch("linux", {}, { finServer: "tcp" }));
    expect({ code: wrongKind.code, ...(wrongKind.details as object) }).toMatchObject({ code: "INTERNAL", probeFinServer: "tcp", finServer: "socket" });
    expect(caught(() => launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "tcp:127.0.0.1:4000" } })).code).toBe("INTERNAL");
    expect(launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "tcp:127.0.0.1:4000" } }, { finServer: "tcp" }).mode).toBe("auto");
    expect(caught(() => launch("win32", {}, { finServer: "socket" })).code).toBe("INTERNAL");
  });

  test("windows_no_sandbox_proof_or_fallback", () => {
    // Q-W (owner, 2026-11-18): Codex's own Windows sandbox as the plain CLI's; no proof, no fallback.
    for (const codexSandbox of ["notProbed", "unavailable", "blocksFin"] as const) {
      expect(launch("win32", {}, { codexSandbox }).startParams).toMatchObject({ sandbox: "workspace-write", approvalPolicy: "on-request", approvalsReviewer: "auto_review" });
      expect(manual("win32", {}, { codexSandbox }).startParams).toMatchObject({ sandbox: "read-only", approvalPolicy: "untrusted", approvalsReviewer: "user" });
    }
  });

  test("windows_sandbox_keys_not_set", () => {
    // Finisher pins no Windows sandbox implementation and no `[windows]` key (Q-W).
    for (const os of ["linux", "darwin", "win32"] as const) {
      for (const l of [launch(os), manual(os), launch(os, {}, { codexSandbox: "blocksFin" })]) {
        const all = JSON.stringify(l);
        expect(all).not.toMatch(/windows\.sandbox|\[windows\]|allowedWindowsSandboxImplementations|windowsSandbox/i);
        expect(overrides(l.argv).filter((o) => /^windows/.test(o))).toEqual([]);
      }
    }
  });

  test("tools_mapping_from_allow_set", () => {
    expect(codexTools(EDITOR)).toEqual({ commands: true, patches: true, webSearch: false, dropped: ["Read", "Grep", "Glob"] });
    expect(codexTools(CRITIC)).toEqual({ commands: true, patches: false, webSearch: false, dropped: ["Read", "Grep", "Glob"] });
    expect(codexTools(["MultiEdit"])).toEqual({ commands: false, patches: true, webSearch: false, dropped: [] });
    expect(codexTools(["Write"]).patches).toBe(true);
    expect(codexTools(["WebSearch", "WebFetch", "NotebookEdit"])).toEqual({ commands: false, patches: false, webSearch: true, dropped: ["WebFetch", "NotebookEdit"] });
    // The built-in agent's own tools are not CLI tools: neither mapped nor noticed.
    expect(codexTools(["workspace_read", "workspace_write", "workspace_list"])).toEqual({ commands: false, patches: false, webSearch: false, dropped: [] });
    expect(codexTools(undefined)).toEqual({ commands: false, patches: false, webSearch: false, dropped: [] });
    // The plan carries the mapping and the dropped names, for the session's notice.
    const l = launch("linux", { tools: [...CRITIC, "WebFetch"] });
    expect(l.tools).toEqual({ commands: true, patches: false, webSearch: false, dropped: ["Read", "Grep", "Glob", "WebFetch"] });
  });

  test("web_search_only_when_allowed", () => {
    const web = (tools: string[]) => overrides(launch("linux", { tools }).argv).filter((o) => o.startsWith("web_search="));
    expect(web(EDITOR)).toEqual(['web_search="disabled"']);
    expect(web([])).toEqual(['web_search="disabled"']);
    expect(web(["WebFetch"])).toEqual(['web_search="disabled"']);
    expect(web([...EDITOR, "WebSearch"])).toEqual(['web_search="live"']);
    expect(launch("linux", { tools: [...EDITOR, "WebSearch"] }).argv).toEqual(golden("linux", "live"));
  });

  test("env_passes_assert_session_env", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const l = launch(os);
      // A process adds only Codex's own switches (Decision 5; `harnessExtra("codex")`): no colour,
      // and Remote Control off (#831, fifth review: `DisabledEphemeral`, no second transport).
      expect(l.env).toEqual({ NO_COLOR: "1", CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED: "1" });
      const merged = { ...envOf(os), ...l.env };
      expect(() => assertSessionEnv(merged, session, { extra: harnessExtra("codex"), platform: os, expect: envOf(os) })).not.toThrow();
      const d = dirs(os);
      // No `CODEX_HOME` in a session's environment (plan 7D Task 19); a session launch is the
      // CLI process (`cliHome`: the sandbox gives it `finisherd`'s at spawn), the probe's is not.
      expect(merged.CODEX_HOME).toBeUndefined();
      expect(l.cliHome).toBe(true);
      expect(merged.HOME).toBe(d.home);
      if (os === "win32") expect(merged.USERPROFILE).toBe(d.home);
      else expect(merged.SHELL).toBe(sessionShell());
      expect(merged).not.toHaveProperty("RUST_LOG");
      // Load-bearing now (§3.1): the environment of Codex's own commands is the session's.
      const set = overrides(l.argv).find((o) => o.startsWith("shell_environment_policy.set="))!;
      expect(set).toBe(tomlSet(envOf(os)));
      expect(set).toContain(`HOME=${JSON.stringify(d.home)}`);
      expect(set).not.toContain(JSON.stringify(PARENT[os].HOME ?? PARENT[os].USERPROFILE));
      expect(overrides(l.argv)).toContain('shell_environment_policy.inherit="none"');
    }
    // A session environment whose `HOME` is the user's is refused, not launched.
    const user = caught(() => launch("linux", { env: { ...envOf("linux"), HOME: "/home/u" } }));
    expect(user.code).toBe("SANDBOX_ENV");
    expect(user.details).toMatchObject({ name: "HOME" });
    // So is one that carries a sign-in variable or names another session's provider directory.
    expect(caught(() => launch("linux", { env: { ...envOf("linux"), OPENAI_API_KEY: "k" } })).code).toBe("SANDBOX_ENV");
    expect(caught(() => launch("linux", { env: { ...envOf("linux"), CODEX_HOME: "/srv/data/agents/OTHER/provider" } })).code).toBe("SANDBOX_ENV");
    expect(caught(() => launch("linux", { env: { ...envOf("linux"), RUST_LOG: "trace" } })).code).toBe("SANDBOX_ENV");
  });

  test("resume_params_per_mode", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      for (const l of [launch(os), manual(os), launch(os, { tools: ["Read", "Edit"] }, { codexSandbox: "unavailable" })]) {
        const s = l.startParams;
        expect(threadResumeParams(l, "thr-1")).toEqual({
          threadId: "thr-1",
          cwd: s.cwd,
          model: s.model,
          sandbox: s.sandbox,
          approvalPolicy: s.approvalPolicy,
          approvalsReviewer: s.approvalsReviewer,
          developerInstructions: s.developerInstructions,
          config: s.config,
        });
      }
    }
    expect(threadResumeParams(manual("linux"), "thr-1")).toMatchObject({ sandbox: "read-only", approvalPolicy: "untrusted", approvalsReviewer: "user" });
    expect(threadResumeParams(launch("linux"), "thr-1")).toMatchObject({ sandbox: "workspace-write", approvalPolicy: "on-request", approvalsReviewer: "auto_review" });
    // A command role resumes as any other: there is no dynamic tool to restore (D2b).
    expect(codexPinFacts()).toEqual({ version: "0.167.0" });
    expect(caught(() => threadResumeParams(launch("linux", { tools: [] }), "")).code).toBe("INVALID_REQUEST");
  });

  test("start_only_fields_absent_on_resume", () => {
    const START_ONLY = ["dynamicTools", "ephemeral", "serviceName"];
    // The pin's schema has no such fields on resume (Decision 4): checked against the generated type.
    const resumeKeys = new Set(Object.keys(ThreadResumeParams.fields));
    for (const k of START_ONLY) expect(resumeKeys.has(k), k).toBe(false);
    for (const l of [launch("linux", { tools: [] }), launch("linux"), manual("linux")]) {
      const r = threadResumeParams(l, "thr-1");
      for (const k of Object.keys(r)) expect(resumeKeys.has(k), k).toBe(true);
      for (const k of START_ONLY) expect(r).not.toHaveProperty(k);
      expect(Schema.decodeUnknownSync(ThreadResumeParams)(r, { onExcessProperty: "error" })).toEqual(r);
    }
  });

  test("no_forced_login_override", () => {
    // Nothing in the launch depends on the sign-in: a ChatGPT plan and an API key get the same
    // argv and thread parameters, and neither restricts the other (Decision 4).
    for (const os of ["linux", "darwin", "win32"] as const) {
      const a = launch(os);
      const b = launch(os);
      expect(b).toEqual(a);
      const all = JSON.stringify(a);
      expect(all).not.toMatch(/forced_login_method|forcedLoginMethod|forced_chatgpt_workspace_id/);
      // Finisher names no sign-in store: the user's own `cli_auth_credentials_store` applies.
      expect(overrides(a.argv).filter((o) => o.startsWith("cli_auth_credentials_store="))).toEqual([]);
      expect(a.startParams.config).toEqual({});
    }
  });
});

describe("review fixes (Task 7)", () => {
  test("cwd_is_exactly_the_session_workspace", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      expect(launch(os).startParams.cwd).toBe(CWD[os]);
      // Another folder that only ends in `workspace/<sid>` is not this session's workspace.
      const other = os === "win32" ? `C:\\elsewhere\\workspace\\${SID}` : `/elsewhere/workspace/${SID}`;
      const e = caught(() => launch(os, { cwd: other }));
      expect(e.code, os).toBe("INTERNAL");
      expect(e.details, os).toMatchObject({ sessionId: SID });
      // Nor a subfolder of it, or the project folder itself.
      for (const cwd of [os === "win32" ? `${CWD[os]}\\sub` : `${CWD[os]}/sub`, PROJECT[os]]) expect(caught(() => launch(os, { cwd })).code, cwd).toBe("INTERNAL");
    }
    // A session environment without `FIN_PROJECT_DIR` is refused before the cwd is trusted.
    const { FIN_PROJECT_DIR: _, ...noProject } = envOf("linux");
    expect(caught(() => launch("linux", { env: noProject })).code).toMatch(/INTERNAL|SANDBOX_ENV/);
  });

  test("toml_strings_escape_exactly", () => {
    // Expected strings are written by hand from TOML 1.0's basic-string rules, not by `JSON.stringify`.
    expect(tomlString('say "hi"')).toBe('"say \\"hi\\""');
    expect(tomlString("C:\\Windows\\System32")).toBe('"C:\\\\Windows\\\\System32"');
    expect(tomlString("a\nb\tc\rd")).toBe('"a\\nb\\tc\\rd"');
    expect(tomlString("del\u007fx")).toBe('"del\\u007Fx"');
    expect(tomlString("nul\u0000bell\u0007")).toBe('"nul\\u0000bell\\u0007"');
    expect(tomlString("é€😀")).toBe('"é€😀"');
    expect(tomlString("")).toBe('""');
    // A lone surrogate is no Unicode scalar value: TOML cannot carry it.
    for (const bad of ["\ud800", "x\udfffy", "\ud83d"]) expect(() => tomlString(bad), JSON.stringify(bad)).toThrow(/Unicode/);
    // Keys: bare where TOML allows (`A-Za-z0-9_-`), quoted otherwise.
    expect(tomlTable({ PATH: "/bin", "ProgramFiles(x86)": "C:\\Program Files (x86)", "a.b": "1", "x-y_9": "2", "": "e" })).toBe(
      '{""="e", PATH="/bin", "ProgramFiles(x86)"="C:\\\\Program Files (x86)", "a.b"="1", x-y_9="2"}',
    );
  });
});

// The fake's tests (`crates/fin-agent-fakes/tests/codex_common`) start `fake-codex` with this
// file's argv: a session's and the probe's, without the binary. The session table of
// `shell_environment_policy.set` is the session environment, not a flag (as `flagsHashOf` masks
// it); a one-entry table stands in for it so the fixture changes only with the flags.
const ARGV_FIXTURE = join(import.meta.dirname, "../../../crates/fin-agent-fakes/tests/fixtures/codex-argv.json");
const ENV_STAND_IN = 'shell_environment_policy.set={PATH="/usr/bin:/bin"}';

test("the fake's argv fixture is what codexLaunch builds now (FIN_UPDATE_FIXTURES=1 rewrites it)", () => {
  const flags = (l: CodexLaunch) => l.argv.slice(1).map((a) => (a.startsWith("shell_environment_policy.set=") ? ENV_STAND_IN : a));
  const id = `host-${"0".repeat(26)}`;
  const env = hostEnv({ harness: "codex", dirs: sessionDirs("/fin/agents", id, "linux"), platform: "linux", parent: { PATH: "/usr/bin:/bin" } });
  const probe = probeLaunch({ env, workspace: `/fin/project/workspace/${id}` }, "linux", "auto", "codex");
  const fixture = { session: flags(launch("linux")), probe: flags(probe), env: { session: launch("linux").env, probe: probe.env } };
  // Neither role has `WebSearch`: the two differ by `--strict-config` alone (the probe's only).
  expect(fixture.session).not.toContain("--strict-config");
  expect(fixture.probe.filter((a) => a !== "--strict-config")).toEqual(fixture.session);
  const text = `${JSON.stringify(fixture, null, 2)}\n`;
  if (process.env.FIN_UPDATE_FIXTURES === "1") writeFileSync(ARGV_FIXTURE, text);
  expect(readFileSync(ARGV_FIXTURE, "utf8")).toBe(text);
});

// Gitea #294 (9S re-check): Codex's `workspace-write` keeps `/tmp` and `$TMPDIR` writable; a
// `FIN_SERVER` socket there could be replaced by an unreviewed command (review B1, #292).
describe("fin's socket under a writable temp folder (Task 10)", () => {
  const SLASH = "sandbox_workspace_write.exclude_slash_tmp=true";
  const ENV_VAR = "sandbox_workspace_write.exclude_tmpdir_env_var=true";
  const keysOf = (l: CodexLaunch) => l.argv.filter((a) => a === SLASH || a === ENV_VAR);

  test("a socket under /tmp keeps /tmp out of the writable roots in auto mode", () => {
    for (const server of ["/tmp/fin/run/fin.sock", "/private/tmp/fin/run/fin.sock"]) {
      const l = launch("linux", { env: { ...envOf("linux"), FIN_SERVER: server } });
      expect(keysOf(l), server).toEqual([SLASH]);
      expect(l.argv[l.argv.indexOf(SLASH) - 1]).toBe("-c");
    }
  });

  test("a socket under the session's TMPDIR keeps it out too", () => {
    const env = envOf("linux");
    const l = launch("linux", { env: { ...env, FIN_SERVER: `${env.TMPDIR}/fin.sock` } });
    expect(keysOf(l)).toEqual([ENV_VAR]);
  });

  test("the thread must answer the exclusion the launch asked for", () => {
    const l = launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "/tmp/fin/run/fin.sock" } });
    const thread = (sandbox: Record<string, unknown>) =>
      ({ approvalPolicy: "on-request", approvalsReviewer: "auto_review", cwd: l.startParams.cwd, modelProvider: "openai", sandbox: { type: "workspaceWrite", networkAccess: false, writableRoots: [], excludeTmpdirEnvVar: false, ...sandbox } }) as unknown as Parameters<typeof checkThread>[0];
    expect(checkThread(thread({ excludeSlashTmp: true }), l)).toBeNull();
    expect(checkThread(thread({ excludeSlashTmp: false }), l)).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "sandbox" } });
    // Without the key, Codex's default is not checked.
    expect(checkThread(thread({ excludeSlashTmp: false }), launch("linux"))).toBeNull();
  });

  test("elsewhere, in manual mode, on the fallback, over TCP or on Windows: Codex's defaults", () => {
    expect(keysOf(launch("linux"))).toEqual([]);
    expect(keysOf(launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "/tmpfoo/fin.sock" } }))).toEqual([]);
    expect(keysOf(manual("linux", { env: { ...envOf("linux"), FIN_SERVER: "/tmp/fin.sock" } }))).toEqual([]);
    expect(keysOf(launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "/tmp/fin.sock" } }, { codexSandbox: "unavailable" }))).toEqual([]);
    expect(keysOf(launch("linux", { env: { ...envOf("linux"), FIN_SERVER: "tcp:127.0.0.1:4000" } }, { finServer: "tcp" }))).toEqual([]);
    expect(keysOf(launch("win32"))).toEqual([]);
  });
});

describe("every Codex app server Finisher starts (#831, fifth review)", () => {
  const pin = codexPinFacts().version;
  const detectArgv = appServerArgs(DETECT_CONFIG, disabledFeatures(pinnedFeatures(pin), DETECT_FEATURES));
  const launches = (["auto", "manual"] as const).flatMap((mode) => [["fin"], ["Bash"], EDITOR, CRITIC, ["Read", "Edit"]].map((tools) => launch("linux", { tools }, {}, undefined, mode)));

  test("remote_control_is_off: Codex's own switch, on the session's, the probe's and detection's account read", () => {
    expect(APP_SERVER_ENV).toEqual({ CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED: "1" });
    for (const l of launches) expect(l.env).toMatchObject(APP_SERVER_ENV);
    // Detection's account read passes it on its spawn (`detect.ts`); the source says so.
    expect(readFileSync(join(import.meta.dirname, "../src/agent/codex/detect.ts"), "utf8")).toMatch(/cliHome: true as const, env: APP_SERVER_ENV/);
  });

  test("code_mode_host_is_always_set_by_finisher: the user's [features.code_mode_host] table (disable_in_process_fallback) never survives", () => {
    // 0.167 merges a `-c features.code_mode_host=<bool>` over a user's table by replacing it
    // (it is not one of `is_structured_feature_path`'s), so neither `--disable` nor the forced
    // `=true` leaves a user's `disable_in_process_fallback = true`, which would start the
    // process-backed host for a role Finisher gave none (core/src/thread_manager.rs).
    const sets = (argv: readonly string[]) => argv.some((a, i) => (argv[i - 1] === "--disable" && a === "code_mode_host") || (argv[i - 1] === "-c" && a === "features.code_mode_host=true"));
    expect(sets(detectArgv)).toBe(true);
    for (const l of launches) expect(sets(l.argv), l.argv.join(" ")).toBe(true);
    // And Finisher never names the table form itself.
    for (const argv of [detectArgv, ...launches.map((l) => l.argv)]) expect(argv.join(" ")).not.toMatch(/code_mode_host\.|disable_in_process_fallback/);
  });
});
