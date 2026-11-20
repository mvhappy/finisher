// The Codex launch plan (plan 7E Task 7, reworked by Task 9R; Decisions 4–7, 9, 19, 21 as
// amended 2026-11-14): the `app-server` argv per OS on the user's own Codex home, every `true`
// row of the pinned `features.txt` classified in `FEATURE_POLICY` and each `off` row disabled,
// `--strict-config` on the probe only, the session environment held to the sandbox contract, `thread/start` and
// `thread/resume` built separately from the generated protocol types, the role's allow-set
// mapped to Codex's tools, and the granular fallback of Decision 7.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import {
  type CodexLaunch,
  codexLaunch,
  codexPinFacts,
  codexTools,
  disabledFeatures,
  FEATURE_POLICY,
  SHELL_DYNAMIC_TOOL,
  threadResumeParams,
  tomlString,
  tomlTable,
} from "../src/agent/codex/launch.ts";
import { probeLaunch } from "../src/agent/codex/probe.ts";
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
const PROBE: CodexProbe = { version: "0.167.0", sandbox: "read-only", approval: "on-request", models: [{ id: MODEL, displayName: "GPT-6.1 Sol", isDefault: true }] };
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
const launch = (os: Os = "linux", s: Partial<SessionSpec> = {}, p: Partial<CodexProbe> = {}, features?: string): CodexLaunch =>
  codexLaunch(session, spec(s, os), { ...PROBE, ...p }, os, { binary: BIN[os], ...(features === undefined ? {} : { features }) });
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
 * The 0.167.0 pin's default-on rows Finisher switches off (`features.txt` order): Decision 6's
 * `off` rows as amended, spelled out here (not read from `FEATURE_POLICY`), with the rows owner
 * question O9 leaves open built `off`.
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
  "code_mode_host",
  "code_mode_interrupt",
  "computer_use",
  "daemon_auto_start",
  "fast_mode",
  "goals",
  "guardian_approval",
  "guardian_reuse_parent_compaction",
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
  "shell_snapshot",
  "shell_tool",
  "skill_mcp_dependency_install",
  "sleep_tool",
  "ultrafast_mode",
  "unified_exec",
  "unified_exec_tty",
  "view_image",
  "workspace_dependencies",
  "write_stdin_approval",
];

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

function golden(os: Os, web: "disabled" | "live" = "disabled"): string[] {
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
    ...OFF_0167.flatMap((f) => ["--disable", f]),
  ];
}

describe("Codex launch plan", () => {
  test.each(["linux", "darwin", "win32"] as const)("argv_matches_decision_4 (%s)", (os) => {
    const l = launch(os);
    expect(l.argv).toEqual(golden(os));
    expect(l.disabledFeatures).toEqual(OFF_0167);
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

  test("every_feature_row_is_classified", () => {
    const l = launch();
    // Every `true` row of the committed `features.txt` is classified, and nothing else is.
    expect(unclassified(COMMITTED)).toEqual([]);
    expect(Object.keys(FEATURE_POLICY).sort()).toEqual(defaultOn(COMMITTED).sort());
    expect(new Set([...OFF_0167, ...DEFAULT_0167])).toEqual(new Set(defaultOn(COMMITTED)));
    // Every `off` row has its `--disable`, no `default` row has one, and no `false` row either.
    expect(disables(l.argv)).toEqual(defaultOn(COMMITTED).filter((f) => FEATURE_POLICY[f] === "off"));
    expect(disables(l.argv)).toEqual(OFF_0167);
    for (const f of DEFAULT_0167) expect(FEATURE_POLICY[f], f).toBe("default");
    for (const f of OFF_0167) expect(FEATURE_POLICY[f], f).toBe("off");
    // Finisher's design, whatever the user configures: Codex's shell, subagents, a skill's MCP install.
    for (const f of ["shell_tool", "unified_exec", "shell_snapshot", "multi_agent", "skill_mcp_dependency_install", "code_mode_host", "guardian_approval"]) expect(disables(l.argv), f).toContain(f);
    // The user's extensions load (accepted trade-offs, spec §8.6.4).
    for (const f of ["hooks", "plugins", "apps", "skill_search"]) expect(disables(l.argv), f).not.toContain(f);
    // A row a re-pin turns on that the table lacks is no launch: decided at the re-pin, never by default.
    const planted = `${COMMITTED}brand_new_default                        stable             true\n`;
    expect(unclassified(planted)).toEqual(["brand_new_default"]);
    const e = caught(() => launch("linux", {}, {}, planted));
    expect({ code: e.code, ...(e.details as object) }).toMatchObject({ code: "INTERNAL", feature: "brand_new_default" });
    expect(caught(() => disabledFeatures(`${COMMITTED}another_one   under development   true\n`)).code).toBe("INTERNAL");
    // A new row that is off by default needs no decision.
    expect(disabledFeatures(`${COMMITTED}quiet_one   under development   false\n`)).toEqual(OFF_0167);
    // A row that is neither true nor false is no feature list: fail closed.
    expect(caught(() => disabledFeatures(`${COMMITTED}garbled stable maybe\n`)).code).toBe("INTERNAL");
    expect(caught(() => disabledFeatures("")).code).toBe("INTERNAL");
  });

  test("thread_params_match", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const l = launch(os);
      expect(l.startParams).toEqual({
        cwd: CWD[os],
        model: MODEL,
        sandbox: "read-only",
        approvalPolicy: "on-request",
        approvalsReviewer: "user",
        developerInstructions: PROMPT,
        ephemeral: false,
        serviceName: "finisher",
        dynamicTools: [SHELL_DYNAMIC_TOOL],
        config: {},
      });
      // The generated type takes it as is (no key Codex does not know).
      expect(Schema.decodeUnknownSync(ThreadStartParams)(l.startParams, { onExcessProperty: "error" })).toEqual(l.startParams);
    }
    expect(SHELL_DYNAMIC_TOOL).toMatchObject({ type: "function", name: "shell", inputSchema: { type: "object", required: ["command"] } });
    expect(Object.keys((SHELL_DYNAMIC_TOOL.inputSchema as { properties: object }).properties).sort()).toEqual(["command", "timeoutMs"]);
    // The cwd is the session's own workspace, nothing else.
    expect(caught(() => launch("linux", { cwd: "/p/P/workspace/OTHER" })).code).toBe("INTERNAL");
    expect(caught(() => launch("linux", { cwd: `/p/P/elsewhere/${SID}` })).code).toBe("INTERNAL");
    expect(caught(() => launch("linux", { cwd: `p/P/workspace/${SID}` })).code).toBe("INTERNAL");
    // A version other than the pin is refused.
    const v = caught(() => launch("linux", {}, { version: "0.166.0" }));
    expect(v.code).toBe("PROVIDER_VERSION");
    expect(v.details).toMatchObject({ harness: "codex", version: "0.166.0", pinned: "0.167.0" });
  });

  test("tools_mapping_from_allow_set", () => {
    expect(codexTools(EDITOR)).toEqual({ shell: true, patches: true, webSearch: false, dropped: ["Read", "Grep", "Glob"] });
    expect(codexTools(CRITIC)).toEqual({ shell: true, patches: false, webSearch: false, dropped: ["Read", "Grep", "Glob"] });
    expect(codexTools(["MultiEdit"])).toEqual({ shell: false, patches: true, webSearch: false, dropped: [] });
    expect(codexTools(["Write"]).patches).toBe(true);
    expect(codexTools(["WebSearch", "WebFetch", "NotebookEdit"])).toEqual({ shell: false, patches: false, webSearch: true, dropped: ["WebFetch", "NotebookEdit"] });
    // The built-in agent's own tools are not CLI tools: neither mapped nor noticed.
    expect(codexTools(["workspace_read", "workspace_write", "workspace_list"])).toEqual({ shell: false, patches: false, webSearch: false, dropped: [] });
    expect(codexTools(undefined)).toEqual({ shell: false, patches: false, webSearch: false, dropped: [] });
    // The plan carries the mapping and the dropped names, for the session's notice.
    const l = launch("linux", { tools: [...CRITIC, "WebFetch"] });
    expect(l.tools).toEqual({ shell: true, patches: false, webSearch: false, dropped: ["Read", "Grep", "Glob", "WebFetch"] });
    expect(l.startParams.dynamicTools).toEqual([SHELL_DYNAMIC_TOOL]);
  });

  test("no_shell_tool_without_fin_or_bash", () => {
    for (const tools of [["Read", "Edit", "Write"], [], ["WebSearch"]]) {
      const l = launch("linux", { tools });
      expect(l.startParams).not.toHaveProperty("dynamicTools");
      expect(l.tools.shell).toBe(false);
      // Codex's own shells stay off whatever the role says (Decision 9).
      expect(disables(l.argv)).toEqual(expect.arrayContaining(["shell_tool", "unified_exec", "unified_exec_tty", "shell_snapshot", "write_stdin_approval"]));
      // Such a role resumes normally: nothing to restore (Decision 4).
      expect(() => threadResumeParams(l, "t-1", { version: "0.167.0", resumeRestoresDynamicTools: false })).not.toThrow();
    }
    for (const tools of [["fin"], ["Bash"]]) expect(launch("linux", { tools }).startParams.dynamicTools).toEqual([SHELL_DYNAMIC_TOOL]);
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
      // A process adds only Codex's own switch (Decision 5; `harnessExtra("codex")`).
      expect(l.env).toEqual({ NO_COLOR: "1" });
      const merged = { ...envOf(os), ...l.env };
      expect(() => assertSessionEnv(merged, session, { extra: harnessExtra("codex"), platform: os, expect: envOf(os) })).not.toThrow();
      const d = dirs(os);
      // No `CODEX_HOME` in a session's environment (plan 7D Task 19); a session launch is the
      // CLI process (`cliHome`: the sandbox gives it `finisherd`'s at spawn), the probe's is not.
      expect(merged.CODEX_HOME).toBeUndefined();
      expect(l.cliHome).toBe(true);
      void d.provider;
      expect(merged.HOME).toBe(d.home);
      if (os === "win32") expect(merged.USERPROFILE).toBe(d.home);
      else expect(merged.SHELL).toBe(sessionShell());
      expect(merged).not.toHaveProperty("RUST_LOG");
      // The second layer, for commands Codex would run itself: the same session environment.
      const set = overrides(l.argv).find((o) => o.startsWith("shell_environment_policy.set="))!;
      expect(set).toBe(tomlSet(envOf(os)));
      expect(set).toContain(`HOME=${JSON.stringify(d.home)}`);
      expect(set).not.toContain(JSON.stringify(PARENT[os].HOME ?? PARENT[os].USERPROFILE));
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

  test("resume_shares_common_settings", () => {
    const pin = { version: "0.167.0", resumeRestoresDynamicTools: false };
    for (const os of ["linux", "darwin", "win32"] as const) {
      const l = launch(os, { tools: ["Read", "Edit"] });
      const s = l.startParams;
      expect(threadResumeParams(l, "thr-1", pin)).toEqual({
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
    expect(caught(() => threadResumeParams(launch("linux", { tools: [] }), "", pin)).code).toBe("INVALID_REQUEST");
  });

  test("start_only_fields_absent_on_resume", () => {
    const START_ONLY = ["dynamicTools", "ephemeral", "serviceName"];
    // The pin's schema has no such fields on resume (Decision 4): checked against the generated type.
    const resumeKeys = new Set(Object.keys(ThreadResumeParams.fields));
    for (const k of START_ONLY) expect(resumeKeys.has(k), k).toBe(false);
    for (const l of [launch("linux", { tools: [] }), launch("linux", {}, {}, undefined)]) {
      const r = threadResumeParams(l, "thr-1", { version: "0.167.0", resumeRestoresDynamicTools: true });
      for (const k of Object.keys(r)) expect(resumeKeys.has(k), k).toBe(true);
      for (const k of START_ONLY) expect(r).not.toHaveProperty(k);
      expect(Schema.decodeUnknownSync(ThreadResumeParams)(r, { onExcessProperty: "error" })).toEqual(r);
    }
  });

  test("resume_with_shell_refused_until_pin_says_restored", () => {
    // Today's pin has not recorded the fact (Task 0 Step 3 is signed-in): absent is false.
    expect(codexPinFacts()).toEqual({ version: "0.167.0", resumeRestoresDynamicTools: false });
    const l = launch("linux");
    for (const pin of [undefined, { version: "0.167.0", resumeRestoresDynamicTools: false }]) {
      const e = caught(() => (pin === undefined ? threadResumeParams(l, "thr-1") : threadResumeParams(l, "thr-1", pin)));
      expect(e.code).toBe("PROVIDER_VERSION");
      expect(e.details).toMatchObject({ harness: "codex", version: "0.167.0", missing: "resumeDynamicTools" });
      expect(e.fix).toBe("start a new session");
    }
    const r = threadResumeParams(l, "thr-1", { version: "0.167.0", resumeRestoresDynamicTools: true });
    expect(r.threadId).toBe("thr-1");
    expect(r).not.toHaveProperty("dynamicTools");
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

  test("granular_fallback_params", () => {
    const GRANULAR = { granular: { sandbox_approval: true, rules: true, mcp_elicitations: false, request_permissions: false, skill_approval: false } };
    const l = launch("linux", {}, { sandbox: "danger-full-access", approval: "granular" });
    expect(l.startParams.sandbox).toBe("danger-full-access");
    expect(l.startParams.approvalPolicy).toEqual(GRANULAR);
    expect(l.startParams.approvalsReviewer).toBe("user");
    expect(Schema.decodeUnknownSync(ThreadStartParams)(l.startParams, { onExcessProperty: "error" })).toEqual(l.startParams);
    // The argv is the same as the read-only launch's: the fallback is thread parameters only.
    expect(l.argv).toEqual(launch("linux").argv);
    const r = threadResumeParams(l, "thr-1", { version: "0.167.0", resumeRestoresDynamicTools: true });
    expect(r.sandbox).toBe("danger-full-access");
    expect(r.approvalPolicy).toEqual(GRANULAR);
    // Read-only with granular approvals is a valid pairing (patches still ask).
    expect(launch("linux", {}, { approval: "granular" }).startParams).toMatchObject({ sandbox: "read-only", approvalPolicy: GRANULAR });
    // Full access with `on-request` would let patches through unasked: never launched.
    const e = caught(() => launch("linux", {}, { sandbox: "danger-full-access", approval: "on-request" }));
    expect(e.code).toBe("PROVIDER_VERSION");
    expect(e.details).toMatchObject({ harness: "codex", missing: "patchApproval" });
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
  const probe = probeLaunch({ env, workspace: `/fin/project/workspace/${id}` }, "linux", "codex");
  const fixture = { session: flags(launch("linux")), probe: flags(probe) };
  // Neither role has `WebSearch`: the two differ by `--strict-config` alone (the probe's only).
  expect(fixture.session).not.toContain("--strict-config");
  expect(fixture.probe.filter((a) => a !== "--strict-config")).toEqual(fixture.session);
  const text = `${JSON.stringify(fixture, null, 2)}\n`;
  if (process.env.FIN_UPDATE_FIXTURES === "1") writeFileSync(ARGV_FIXTURE, text);
  expect(readFileSync(ARGV_FIXTURE, "utf8")).toBe(text);
});
