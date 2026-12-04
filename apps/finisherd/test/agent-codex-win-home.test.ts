// #861 (judge ruling on #832, comment 17561): Codex's Windows build.
// 1. The probe's throwaway home: on Windows Codex reads its home through the profile API, so the
//    probe sets `CODEX_HOME` to its throwaway `HOME\.codex` (only there, only the probe); a real
//    session never has one (plan 7D Task 19), and the isolation check still refuses the user's own.
// 2. `secret_auth_storage`, on by default in the Windows build: a per-OS section of the pinned
//    features (`features.win32.txt`), classified for Windows alone (`FEATURE_POLICY_WIN32`).
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { mergeFeatureRows } from "../src/agent/codex/features-os.ts";
import { codexLaunch, codexPinFacts, disabledFeatures, FEATURE_POLICY, FEATURE_POLICY_WIN32, featurePolicy, PROBE_WINDOWS_SANDBOX, pinnedFeatures } from "../src/agent/codex/launch.ts";
import { probeLaunch, probeSpawnEnv, windowsHomeSpellings } from "../src/agent/codex/probe.ts";
import { checkInitialize, checkThread } from "../src/agent/codex/probe-check.ts";
import { assertSessionEnv, assertSpawnEnv, harnessExtra, hostEnv, probeCodexHome, sessionEnv } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";

const HOST = `host-${"0".repeat(26)}`;
const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const parent = (os: NodeJS.Platform) => (os === "win32" ? { Path: "C:\\Windows\\System32", SystemRoot: "C:\\Windows" } : { PATH: "/usr/bin:/bin" });
const hostEnvOf = (os: NodeJS.Platform) => hostEnv({ harness: "codex", dirs: sessionDirs(os === "win32" ? "C:\\fin\\agents" : "/fin/agents", HOST, os), platform: os, parent: parent(os) });
const host = { id: HOST, harness: "codex" } as const;
const codex = { harness: "codex" } as const;
const THROWAWAY = (env: Record<string, string>) => probeCodexHome(env.HOME!);
const RAW = readFileSync(new URL("../../../vendor/codex/0.167.0/features.txt", import.meta.url), "utf8");
const WIN = readFileSync(new URL("../../../vendor/codex/0.167.0/features.win32.txt", import.meta.url), "utf8");
const rows = (t: string) => t.split("\n").map((l) => l.trim().split(/\s+/)).filter((r) => r.length >= 3);

describe("the probe's CODEX_HOME on Windows (#861)", () => {
  test("the_probe_spawn_env_has_CODEX_HOME_exactly_on_win32", () => {
    const env = hostEnvOf("win32");
    const home = THROWAWAY(env);
    expect(home).toBe(`${env.HOME}\\.codex`);
    const launch = { NO_COLOR: "1" };
    expect(probeSpawnEnv(launch, home, "win32")).toEqual({ NO_COLOR: "1", CODEX_HOME: home });
    for (const os of ["linux", "darwin"] as const) expect(probeSpawnEnv(launch, "/h/.codex", os)).toEqual({ NO_COLOR: "1" });
    expect(launch).toEqual({ NO_COLOR: "1" });
  });

  test("the_probe_launch_and_its_flags_hash_do_not_carry_it", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const env = hostEnvOf(os);
      const l = probeLaunch({ env, workspace: os === "win32" ? `C:\\fin\\project\\workspace\\${HOST}` : `/fin/project/workspace/${HOST}` }, os, "manual", os === "win32" ? "codex.exe" : "codex");
      expect(l.env, os).toEqual({ NO_COLOR: "1" });
      expect(env.CODEX_HOME, os).toBeUndefined();
    }
  });

  test("a_host_sandbox_on_win32_may_name_its_throwaway_home_and_no_other", () => {
    const env = hostEnvOf("win32");
    const ok = { ...env, CODEX_HOME: THROWAWAY(env) };
    expect(() => assertSessionEnv(ok, host, { host: true, platform: "win32", extra: harnessExtra("codex"), expect: env })).not.toThrow();
    expect(() => assertSpawnEnv({ CODEX_HOME: ok.CODEX_HOME }, host, "win32", true)).not.toThrow();
    // The user's own home, another spelling, another folder under the throwaway: refused.
    for (const home of ["C:\\Users\\u\\.codex", `${env.HOME}\\.codex\\`, `${env.HOME}\\other`, env.HOME!]) {
      expect(() => assertSessionEnv({ ...env, CODEX_HOME: home }, host, { host: true, platform: "win32", extra: harnessExtra("codex") }), home).toThrow(/CLI home variable outside the CLI process/);
    }
    expect(() => assertSessionEnv({ ...env, codex_home: ok.CODEX_HOME }, host, { host: true, platform: "win32", extra: harnessExtra("codex") })).toThrow(/CLI home variable/);
  });

  test("no_other_platform_and_no_real_session_may_set_it", () => {
    // Another platform's host sandbox.
    for (const os of ["linux", "darwin"] as const) {
      const env = hostEnvOf(os);
      const home = `${env.HOME}/.codex`;
      expect(() => assertSessionEnv({ ...env, CODEX_HOME: home }, host, { host: true, platform: os, extra: harnessExtra("codex") }), os).toThrow(/CLI home variable/);
      expect(() => assertSpawnEnv({ CODEX_HOME: home }, host, os, true), os).toThrow(/outside the harness's/);
    }
    // A session's own process on Windows (not a host sandbox), and the spawn without the host flag.
    const dirs = sessionDirs("C:\\fin\\agents", SID, "win32");
    const session = sessionEnv({ session: { id: SID, harness: "codex" }, server: "\\\\.\\pipe\\fin", projectDir: "C:\\p", dirs, parent: parent("win32"), platform: "win32" });
    const s = { id: SID, harness: "codex" } as const;
    expect(() => assertSessionEnv({ ...session, CODEX_HOME: probeCodexHome(session.HOME!) }, s, { platform: "win32", extra: harnessExtra("codex") })).toThrow(/CLI home variable/);
    expect(() => assertSpawnEnv({ CODEX_HOME: "C:\\x" }, s, "win32")).toThrow(/outside the harness's/);
    expect(() => assertSpawnEnv({ CODEX_HOME: "C:\\x" }, { id: HOST, harness: "claudeCode" }, "win32", true)).toThrow();
  });

  test("a_real_sessions_launch_never_has_CODEX_HOME", () => {
    for (const os of ["linux", "darwin", "win32"] as const) {
      const dirs = sessionDirs(os === "win32" ? "C:\\fin\\agents" : "/fin/agents", SID, os);
      const env = sessionEnv({ session: { id: SID, harness: "codex" }, server: os === "win32" ? "\\\\.\\pipe\\fin" : "/run/fin.sock", projectDir: os === "win32" ? "C:\\p" : "/p", dirs, parent: parent(os), platform: os });
      const session = { id: SID, harness: "codex" } as Session;
      const spec = { sessionId: SID, projectId: "P", model: "m", role: "editor" as const, mode: "draft" as const, system: "s", cwd: os === "win32" ? `C:\\p\\workspace\\${SID}` : `/p/workspace/${SID}`, env, providerRef: null, tools: ["fin"] };
      const probe = { version: codexPinFacts().version, mode: "manual", finServer: os === "win32" ? "pipe" : "socket", sandbox: "direct", codexSandbox: "ok", models: [] } as never;
      const l = codexLaunch(session, spec, probe, os, { binary: os === "win32" ? "codex.exe" : "codex", mode: "manual" });
      expect(Object.keys(l.env), os).toEqual(["NO_COLOR"]);
      expect(env.CODEX_HOME, os).toBeUndefined();
    }
  });

  test("the_throwaway_home_is_made_and_named_as_codex_resolves_it", async () => {
    // `CODEX_HOME` must exist (the real binary refuses a missing one), and Codex answers it resolved.
    // Resolved first: macOS's `/tmp` is itself a link, which would make a third spelling.
    const dir = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexhome-")));
    try {
      mkdirSync(join(dir, "real"));
      symlinkSync(join(dir, "real"), join(dir, "link"), "dir");
      const home = join(dir, "link", "tmp", "home", ".codex");
      mkdirSync(join(dir, "real", "tmp", "home"), { recursive: true });
      const spellings = await windowsHomeSpellings(home);
      expect(existsSync(home)).toBe(true);
      expect(spellings).toEqual([home, realpathSync.native(home)]);
      expect(spellings[1]).toBe(join(dir, "real", "tmp", "home", ".codex"));
      expect(checkInitialize({ userAgent: `codex_cli_rs/${codexPinFacts().version} (Linux)`, codexHome: spellings[1] } as never, codexPinFacts().version, spellings)).toBeNull();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("the_isolation_check_still_refuses_the_users_real_home", () => {
    const throwaway = THROWAWAY(hostEnvOf("win32"));
    const answer = (codexHome: string) => ({ userAgent: `codex_cli_rs/${codexPinFacts().version} (Windows 11; x86_64) WindowsTerminal`, codexHome }) as never;
    expect(checkInitialize(answer(throwaway), codexPinFacts().version, throwaway)).toBeNull();
    // Without `CODEX_HOME` Codex answers its profile's `.codex`: the check refuses it.
    const refused = checkInitialize(answer("C:\\Users\\u\\.codex"), codexPinFacts().version, throwaway);
    expect(refused).toMatchObject({ code: "PROVIDER_VERSION", details: { missing: "isolation", item: "codexHome" } });
  });
});

describe("the Windows section of the pinned features (#861)", () => {
  const WIN_LIST = pinnedFeatures(codexPinFacts().version, "win32");

  test("the_committed_sections: default is the Linux list, Windows turns secret_auth_storage on", () => {
    expect(rows(WIN)).toEqual([["secret_auth_storage", "stable", "true"]]);
    const v = codexPinFacts().version;
    expect(pinnedFeatures(v, "linux")).toBe(RAW);
    expect(pinnedFeatures(v, "darwin")).toBe(RAW);
    expect(rows(RAW).find((r) => r[0] === "secret_auth_storage")!.at(-1)).toBe("false");
    expect(rows(WIN_LIST).find((r) => r[0] === "secret_auth_storage")!.at(-1)).toBe("true");
    // Nothing else differs, in the same order.
    expect(rows(WIN_LIST).map((r) => r[0])).toEqual(rows(RAW).map((r) => r[0]));
    expect(rows(WIN_LIST).filter((r, i) => r.join(" ") !== rows(RAW)[i]!.join(" ")).map((r) => r[0])).toEqual(["secret_auth_storage"]);
  });

  test("the_row_is_classified_for_windows_only", () => {
    expect(FEATURE_POLICY_WIN32).toEqual({ secret_auth_storage: "default" });
    expect(Object.hasOwn(FEATURE_POLICY, "secret_auth_storage")).toBe(false);
    expect(featurePolicy("secret_auth_storage", "win32")).toBe("default");
    for (const os of ["linux", "darwin"] as const) expect(featurePolicy("secret_auth_storage", os)).toBeUndefined();
    expect(featurePolicy("shell_tool", "win32")).toBe("role");
    // Every default-on row of Windows' list is classified for Windows, and the win32 table holds nothing else.
    const on = rows(WIN_LIST).filter((r) => r.at(-1) === "true").map((r) => r[0]!);
    expect(on.filter((f) => featurePolicy(f, "win32") === undefined)).toEqual([]);
    expect(Object.keys(FEATURE_POLICY_WIN32).every((f) => on.includes(f) && !Object.hasOwn(FEATURE_POLICY, f))).toBe(true);
  });

  test("windows_accepts_secret_auth_storage_on_and_leaves_it_to_the_user", () => {
    for (const commands of [true, false]) {
      for (const mode of ["auto", "manual"] as const) {
        const off = disabledFeatures(WIN_LIST, { commands, mode, os: "win32" });
        expect(off, `${commands} ${mode}`).not.toContain("secret_auth_storage");
        expect(off).toEqual(disabledFeatures(RAW, { commands, mode, os: "win32" }));
      }
    }
  });

  test("linux_stays_strict_and_any_other_new_windows_row_fails", () => {
    for (const os of ["linux", "darwin"] as const) {
      expect(() => disabledFeatures(WIN_LIST, { commands: true, mode: "auto", os }), os).toThrow(/turns on secret_auth_storage, which Finisher has not classified/);
    }
    const another = mergeFeatureRows(WIN_LIST, "brand_new_windows_row stable true\n");
    expect(() => disabledFeatures(another, { commands: true, mode: "auto", os: "win32" })).toThrow(/turns on brand_new_windows_row, which Finisher has not classified/);
    // The row on Linux's own list is no more allowed than before.
    expect(() => disabledFeatures(mergeFeatureRows(RAW, "brand_new stable true\n"), { commands: true, mode: "auto", os: "linux" })).toThrow(/brand_new/);
  });

  test("the_merge_equals_scripts_codex_pin_mjs", () => {
    // `scripts/codex-pin.test.mjs` asserts the same case against the script's own copy of the merge.
    expect(mergeFeatureRows("a stable true\nb under development false\n", "b under development true\nc stable true\n")).toBe("a stable true\nb under development true\nc stable true\n");
  });

  test("a_windows_launch_reads_the_windows_list", () => {
    const dirs = sessionDirs("C:\\fin\\agents", HOST, "win32");
    const env = hostEnv({ harness: "codex", dirs, platform: "win32", parent: parent("win32") });
    const l = probeLaunch({ env, workspace: `C:\\fin\\project\\workspace\\${HOST}` }, "win32", "auto", "codex.exe");
    expect(l.disabledFeatures).not.toContain("secret_auth_storage");
  });
});

describe("Codex's Windows sandbox (#861, judge ruling (a) on #832)", () => {
  const launchOf = (os: NodeJS.Platform, mode: "auto" | "manual") => {
    const env = hostEnvOf(os);
    return probeLaunch({ env, workspace: os === "win32" ? `C:\\fin\\project\\workspace\\${HOST}` : `/fin/project/workspace/${HOST}` }, os, mode, os === "win32" ? "codex.exe" : "codex");
  };
  /** A real session's launch (not the probe's). */
  const sessionLaunchOf = (os: NodeJS.Platform, mode: "auto" | "manual") => {
    const dirs = sessionDirs(os === "win32" ? "C:\\fin\\agents" : "/fin/agents", SID, os);
    const env = sessionEnv({ session: { id: SID, harness: "codex" }, server: os === "win32" ? "\\\\.\\pipe\\fin" : "/run/fin.sock", projectDir: os === "win32" ? "C:\\p" : "/p", dirs, parent: parent(os), platform: os });
    const spec = { sessionId: SID, projectId: "P", model: "m", role: "editor" as const, mode: "draft" as const, system: "s", cwd: os === "win32" ? `C:\\p\\workspace\\${SID}` : `/p/workspace/${SID}`, env, providerRef: null, tools: ["fin"] };
    const probe = { version: codexPinFacts().version, mode, finServer: os === "win32" ? "pipe" : "socket", sandbox: "direct", codexSandbox: "ok", models: [] } as never;
    return codexLaunch({ id: SID, harness: "codex" } as Session, spec, probe, os, { binary: os === "win32" ? "codex.exe" : "codex", mode });
  };
  const overrides = (argv: readonly string[]) => argv.filter((a, i) => argv[i - 1] === "-c" && /^windows\./.test(a));
  /** `thread/start`'s answer to `l` with the sandbox Codex ran it in. */
  const answer = (l: { startParams: { approvalPolicy?: unknown; approvalsReviewer?: unknown; cwd?: unknown } }, sandbox: unknown) =>
    ({ approvalPolicy: l.startParams.approvalPolicy, approvalsReviewer: l.startParams.approvalsReviewer, cwd: l.startParams.cwd, modelProvider: "openai", sandbox }) as never;
  const readOnly = { type: "readOnly", networkAccess: false };

  test("only_the_probe_on_windows_asks_for_the_unelevated_sandbox", () => {
    expect(PROBE_WINDOWS_SANDBOX).toBe('windows.sandbox="unelevated"');
    for (const mode of ["auto", "manual"] as const) {
      expect(overrides(launchOf("win32", mode).argv), mode).toEqual([PROBE_WINDOWS_SANDBOX]);
      for (const os of ["linux", "darwin"] as const) expect(overrides(launchOf(os, mode).argv), `${os} ${mode}`).toEqual([]);
      // Real sessions, on every OS: the user's own configuration, no sandbox level, no `CODEX_HOME`.
      for (const os of ["linux", "darwin", "win32"] as const) {
        const l = sessionLaunchOf(os, mode);
        expect(l.argv.join(" "), `${os} ${mode}`).not.toContain("windows");
        expect(overrides(l.argv)).toEqual([]);
        expect(Object.keys(l.env)).toEqual(["NO_COLOR"]);
        expect(l.cliHome).toBe(true);
      }
    }
  });

  test("the_probe_on_windows_never_accepts_a_read_only_thread", () => {
    const l = launchOf("win32", "auto");
    expect(l.startParams.sandbox).toBe("workspace-write");
    expect(checkThread(answer(l, readOnly), l)).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "codex", missing: "windowsSandboxSetup", item: "sandbox" } });
    expect(checkThread(answer(l, { type: "workspaceWrite", networkAccess: false, writableRoots: [l.startParams.cwd] }), l)).toBeNull();
  });

  test("a_real_windows_thread_answered_read_only_for_workspace_write_is_its_own_refusal", () => {
    const l = sessionLaunchOf("win32", "auto");
    expect(l.startParams.sandbox).toBe("workspace-write");
    const e = checkThread(answer(l, readOnly), l);
    expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "codex", missing: "windowsSandbox", item: "sandbox" } });
    expect(e?.message).toMatch(/Windows sandbox is not set up/);
    expect(e?.fix).toMatch(/setup-default-sandbox/);
  });

  test("the_refusals_need_a_windows_workspace_write_request_and_the_network_as_asked", () => {
    const linux = launchOf("linux", "auto");
    expect(checkThread(answer(linux, readOnly), linux)).toMatchObject({ details: { missing: "sandbox", item: "sandbox" } });
    for (const l of [launchOf("win32", "auto"), sessionLaunchOf("win32", "auto")]) {
      // The network on in the answer is not the request's: the generic mismatch.
      expect(checkThread(answer(l, { type: "readOnly", networkAccess: true }), l)).toMatchObject({ details: { missing: "sandbox" } });
      expect(checkThread(answer(l, { type: "dangerFullAccess" }), l)).toMatchObject({ details: { missing: "sandbox" } });
    }
    // Manual mode asks for read-only, which is what Codex answers.
    for (const l of [launchOf("win32", "manual"), sessionLaunchOf("win32", "manual")]) expect(checkThread(answer(l, readOnly), l)).toBeNull();
  });
});
