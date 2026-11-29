// Claude Code's own Bash sandbox, the review of 7D Task 20 (S1, S5, nit): where Finisher's profile
// confines the CLI process (and only there) no sandbox keys are written; the probe asks the CLI's
// `sandbox status` only of versions known to have it, and never trusts an answer from before the
// host's helpers changed.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { instanceSandbox, type InstanceSandbox, sandboxKeys, sandboxNotice, settleSandbox, unconfinedBash } from "../src/agent/claude/bash-sandbox.ts";
import { underFinisherProfile } from "../src/agent/claude/bash-sandbox.ts";
import { classifyPosture, parseSandboxDialog, readSettingsSources, settingsSources } from "../src/agent/claude/sandbox-posture.ts";
import { openSessionSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { directServer } from "../src/agent/sandbox-input.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";

const WIN = process.platform === "win32";
const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-bash-sandbox-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const SESSION = { id: "01S0000000000000000000000A", projectId: "01P0000000000000000000000A", harness: "claudeCode", mode: "draft" } as unknown as Session;

function deps(status: () => SandboxStatus, cliConfigDir: boolean, listenerFor?: SessionSandboxDeps["listenerFor"]): SessionSandboxDeps {
  const data = join(tmp, "data");
  const project = join(tmp, "P");
  for (const d of [data, project, join(tmp, "hosts"), join(tmp, "claude-home")]) mkdirSync(d, { recursive: true, mode: 0o700 });
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8", ...(cliConfigDir ? { CLAUDE_CONFIG_DIR: join(tmp, "claude-home") } : {}) };
  return { serverData: data, projectDirOf: () => project, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:4711", status, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts"), ...(listenerFor === undefined ? {} : { listenerFor }) };
}

async function within<A>(open: Effect.Effect<SessionSandbox, unknown, Scope.Scope>, f: (box: SessionSandbox) => Promise<A> | A): Promise<A> {
  const scope = await Effect.runPromise(Scope.make());
  try {
    return await f(await Effect.runPromise(Scope.provide(scope)(open) as Effect.Effect<SessionSandbox>));
  } finally {
    await Effect.runPromise(Scope.close(scope, Exit.void));
  }
}

describe("under Finisher's profile (review S1)", () => {
  test("only an enforced profile around the CLI process counts, never a launcher that confines nothing", () => {
    const enforced = { kind: "enforced", detail: "x" } as const;
    const off = { kind: "disabled", reason: "landlockDisabled" } as const;
    expect(underFinisherProfile({ mode: "launcher", status: enforced })).toBe(true);
    // Landlock off: the launcher starts the CLI but confines nothing (F2).
    expect(underFinisherProfile({ mode: "launcher", status: off })).toBe(false);
    // The CLI process alone `direct` (O5).
    expect(underFinisherProfile({ mode: "launcher", status: enforced, cliUnconfined: "O5" })).toBe(false);
    expect(underFinisherProfile({ mode: "direct", status: { kind: "disabled", reason: "profileNotReady" } })).toBe(false);
    expect(underFinisherProfile(undefined)).toBe(false);
  });

  test.skipIf(WIN)("a session sandbox opened under FIN_TEST_SANDBOX_READY with Landlock disabled is not Finisher's profile", async () => {
    // `CLAUDE_CONFIG_DIR` set (no O5): the CLI process would be launched under the launcher.
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "disabled", reason: "landlockDisabled" }), true)), (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliUnconfined).toBeUndefined();
      expect(underFinisherProfile(box)).toBe(false);
    });
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "enforced", detail: "stub" }), true)), (box) => {
      expect(underFinisherProfile(box)).toBe(true);
    });
    // On `~/.claude` (O5) the CLI process alone runs `direct`, enforced or not.
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "enforced", detail: "stub" }), false)), (box) => {
      expect(underFinisherProfile(box)).toBe(false);
    });
  });
});

// ---- #296: Finisher's one allowance, the session's own check, what was loosened ----

/** `get_sandbox_dialog`'s answer as 2.1.327 gave it (unsigned, Linux, 2026-11-26), Finisher's keys alone. */
const DIALOG = {
  supported: true,
  locked: true,
  overrides_locked: true,
  policy_origins: [],
  enabled: true,
  enabled_in_settings: true,
  mode: "regular",
  auto_allow_available: true,
  no_sandbox_allowed: true,
  unsandboxed_fallback: false,
  dependencies: { errors: [], warnings: [] },
  excluded_commands: [],
  restrictions: { fs_deny_read: [], fs_allow_read: [], fs_allow_write: [], fs_deny_write: [], network_allowed_domains: ["127.0.0.1:4100"], network_denied_domains: [], network_managed: false, unix_sockets: [], allow_all_unix_sockets: false, ignored_glob_patterns: [] },
};
const KEYS = sandboxKeys("linux", "tcp:127.0.0.1:4100")!;
const dialog = (o: { top?: Record<string, unknown>; r?: Record<string, unknown> }) => parseSandboxDialog({ ...DIALOG, ...o.top, restrictions: { ...DIALOG.restrictions, ...o.r } })!;
const USER = "/u/.claude/settings.json";

describe("the session's own sandbox check (#296 Q3, Q6)", () => {
  test("finisher_keys_alone_are_on", () => {
    expect(classifyPosture(dialog({}), KEYS, [])).toEqual({ started: true, loosened: [], sites: [], ignored: [] });
  });

  test("dialog_unreadable_is_undefined: an older CLI or a fake's empty answer", () => {
    for (const body of [{}, null, "x", { enabled: true }, { ...DIALOG, restrictions: undefined }]) expect(parseSandboxDialog(body)).toBeUndefined();
  });

  test("not_started_names_the_cli_reason", () => {
    const d = dialog({ top: { enabled: false, unavailable_reason: "sandbox is enabled but dependencies are missing: socat not installed" } });
    expect(classifyPosture(d, KEYS, [])).toMatchObject({ started: false, reason: expect.stringMatching(/socat not installed/) });
  });

  // #296 review B1: finisherd reads no file under the CLI's home, so a user's (or project's)
  // setting is named "your Claude settings"; only the managed files are read and named.
  const MANAGED = "/etc/claude-code/managed-settings.json";
  const YOURS = "your Claude settings";

  test("each_loosening_named: managed files by path, the rest as your Claude settings", () => {
    const managed = { file: MANAGED, settings: { sandbox: { excludedCommands: ["docker"], network: { allowAllUnixSockets: true } } } };
    const d = dialog({ top: { excluded_commands: ["docker", "git"] }, r: { fs_allow_write: ["/tmp/x"], allow_all_unix_sockets: true, unix_sockets: ["/a.sock"], network_allowed_domains: ["localhost:5000", "example.com", "127.0.0.1:4100"] } });
    const p = classifyPosture(d, KEYS, [managed]);
    expect(p.started).toBe(true);
    expect(p.loosened).toEqual([
      { setting: "sandbox.excludedCommands", values: ["docker", "git"], from: [MANAGED, YOURS] },
      { setting: "sandbox.filesystem.allowWrite", values: ["/tmp/x"], from: [YOURS] },
      { setting: "sandbox.network.allowUnixSockets", values: ["/a.sock"], from: [YOURS] },
      { setting: "sandbox.network.allowAllUnixSockets", from: [MANAGED] },
      { setting: "sandbox.network.allowedDomains", values: ["localhost:5000"], from: [YOURS] },
    ]);
    expect(p.sites).toEqual(["example.com"]);
  });

  test("read_holes (#189): Finisher's own allowRead is no loosening; any other is, named", () => {
    const keys = { ...KEYS, filesystem: { allowRead: ["/d/agents/S/tmp", "/d/agents/S/credential.json"] } };
    expect(classifyPosture(dialog({ r: { fs_allow_read: ["/d/agents/S/tmp"] } }), keys, [])).toEqual({ started: true, loosened: [], sites: [], ignored: [] });
    expect(classifyPosture(dialog({ r: { fs_allow_read: ["/d/agents/S/tmp", "/u/.ssh"] } }), keys, []).loosened).toEqual([{ setting: "sandbox.filesystem.allowRead", values: ["/u/.ssh"], from: [YOURS] }]);
    // An answer without the key (before 2.1.325) reads as no holes; a malformed one is no answer.
    const { fs_allow_read: _r, ...older } = DIALOG.restrictions;
    expect(parseSandboxDialog({ ...DIALOG, restrictions: older })?.allowRead).toEqual([]);
    expect(parseSandboxDialog({ ...DIALOG, restrictions: { ...DIALOG.restrictions, fs_allow_read: "x" } })).toBeUndefined();
  });

  test("own_write_hole (#189): the session's CLI temporary directory in allowWrite is no loosening; another is", () => {
    const keys = { ...KEYS, filesystem: { allowRead: ["/t/fin-cli-ab/S"], allowWrite: ["/t/fin-cli-ab/S"] } };
    expect(classifyPosture(dialog({ r: { fs_allow_write: ["/t/fin-cli-ab/S"] } }), keys, []).loosened).toEqual([]);
    expect(classifyPosture(dialog({ r: { fs_allow_write: ["/t/fin-cli-ab/S", "/x"] } }), keys, []).loosened).toEqual([{ setting: "sandbox.filesystem.allowWrite", values: ["/x"], from: ["your Claude settings"] }]);
  });

  test("ignored_rules (review S2): the CLI's ignored glob patterns naming Finisher's own Read denies, in any form", () => {
    const rules = ["Read(//srv/d [(]x[)])", "Read(//srv/d [(]x[)]/**)", "Read(//home/u/.ssh/**)"];
    expect(classifyPosture(dialog({}), KEYS, [], rules).ignored).toEqual([]);
    // Another's pattern is not ours; ours as the rule, its `//` path or its one-slash path.
    expect(classifyPosture(dialog({ r: { ignored_glob_patterns: ["/x/*.png"] } }), KEYS, [], rules).ignored).toEqual([]);
    for (const form of ["Read(//srv/d [(]x[)]/**)", "//srv/d [(]x[)]/**", "/srv/d [(]x[)]/**"]) {
      expect(classifyPosture(dialog({ r: { ignored_glob_patterns: [form] } }), KEYS, [], rules).ignored).toEqual([form]);
    }
    expect(parseSandboxDialog({ ...DIALOG, restrictions: { ...DIALOG.restrictions, ignored_glob_patterns: 3 } })).toBeUndefined();
  });

  test("managed_scalars_the_dialog_hides: local binding, weaker nesting, own proxy ports (review B3)", () => {
    // `--settings` writes these as false and unset; a managed policy outranks it and the dialog does not show them.
    const managed = { file: MANAGED, settings: { sandbox: { enableWeakerNestedSandbox: true, network: { allowLocalBinding: true, httpProxyPort: 8888, socksProxyPort: 1080 } } } };
    expect(classifyPosture(dialog({}), KEYS, [managed]).loosened).toEqual([
      { setting: "sandbox.network.allowLocalBinding", from: [MANAGED] },
      { setting: "sandbox.enableWeakerNestedSandbox", from: [MANAGED] },
      { setting: "sandbox.network.httpProxyPort", values: ["8888"], from: [MANAGED] },
      { setting: "sandbox.network.socksProxyPort", values: ["1080"], from: [MANAGED] },
    ]);
    expect(classifyPosture(dialog({}), KEYS, [{ file: MANAGED, settings: { sandbox: { enableWeakerNestedSandbox: false, network: { allowLocalBinding: false } } } }]).loosened).toEqual([]);
  });

  test("keys_pin_the_scalars_the_dialog_hides (review B3): a --settings scalar wins over the user's", () => {
    for (const os of ["linux", "darwin"] as const) expect(sandboxKeys(os, "tcp:127.0.0.1:4100")).toMatchObject({ enableWeakerNestedSandbox: false, network: { allowLocalBinding: false } });
    expect(sandboxKeys("darwin", "/run/fin.sock")).toMatchObject({ enableWeakerNestedSandbox: false, network: { allowLocalBinding: false, allowUnixSockets: ["/run/fin.sock"] } });
    expect(sandboxKeys("linux", "/run/fin.sock")).toMatchObject({ enableWeakerNestedSandbox: false, network: { allowLocalBinding: false } });
  });

  test("scalars_a_policy_overrides: auto-allow and the per-call escape", () => {
    const d = dialog({ top: { mode: "auto-allow", unsandboxed_fallback: true, policy_origins: ["remote"] } });
    expect(classifyPosture(d, KEYS, []).loosened).toEqual([
      { setting: "sandbox.autoAllowBashIfSandboxed", from: ["managed policy (remote)", YOURS] },
      { setting: "sandbox.allowUnsandboxedCommands", from: ["managed policy (remote)", YOURS] },
    ]);
  });

  test("unread_source_is_your_settings: no managed file holds it and no other policy is listed", () => {
    expect(classifyPosture(dialog({ top: { excluded_commands: ["git"], policy_origins: ["file"] } }), KEYS, []).loosened).toEqual([{ setting: "sandbox.excludedCommands", values: ["git"], from: [YOURS] }]);
  });

  test("local_hosts_are_connections_websites_are_sites (review O7: every spelling of this machine)", () => {
    const local = ["127.0.0.2:80", "localhost", "localhost.", "LOCALHOST.:8080", "[::1]:9", "*", "*.localhost", "0.0.0.0:1", "0.0.0.0", "[::ffff:127.0.0.1]:80", "[::]", "127.1", "2130706433", "0x7f000001:80", "0177.0.0.1", "017700000001", "*.localhost.", "[::ffff:7f00:1]:80", "[0:0:0:0:0:ffff:7f00:1]"];
    const sites = ["api.example.com", "*.github.com", "127.example.com", "10.0.0.1", "[::ffff:a00:1]"];
    const p = classifyPosture(dialog({ r: { network_allowed_domains: [...local, ...sites, "127.0.0.1:4100"] } }), KEYS, []);
    expect(p.loosened).toEqual([{ setting: "sandbox.network.allowedDomains", values: local, from: [YOURS] }]);
    expect(p.sites).toEqual(sites);
  });

  test("macos_finisher_socket_is_not_extra", () => {
    const keys = sandboxKeys("darwin", "/run/fin.sock")!;
    expect(classifyPosture(dialog({ r: { unix_sockets: ["/run/fin.sock"], network_allowed_domains: [] } }), keys, []).loosened).toEqual([]);
  });

  test("settings_sources_are_the_managed_ones_only (review B1): never the CLI home", () => {
    expect(settingsSources("linux")).toEqual(["/etc/claude-code/managed-settings.json", "/etc/claude-code/managed-settings.d"]);
    expect(settingsSources("darwin")).toEqual(["/Library/Application Support/ClaudeCode/managed-settings.json", "/Library/Application Support/ClaudeCode/managed-settings.d"]);
  });

  test("read_settings_sources: drop-ins sorted, unreadable files skipped", async () => {
    const d = join(tmp, "managed-settings.d");
    mkdirSync(d);
    writeFileSync(join(d, "b.json"), JSON.stringify({ sandbox: { excludedCommands: ["b"] } }));
    writeFileSync(join(d, "a.json"), JSON.stringify({ sandbox: { excludedCommands: ["a"] } }));
    writeFileSync(join(d, "c.txt"), "not json either");
    writeFileSync(join(tmp, "bad.json"), "{");
    const got = await readSettingsSources([join(tmp, "missing.json"), d, join(tmp, "bad.json")]);
    expect(got.map((s) => s.file)).toEqual([join(d, "a.json"), join(d, "b.json")]);
  });
});

describe("the instance's notice after its own check (#296 Q3, Q6)", () => {
  const proved = (os: NodeJS.Platform = "linux"): InstanceSandbox => instanceSandbox({ setting: true, os, underProfile: false, probe: { enabled: true, proof: "pass", canary: true }, finServer: "tcp:127.0.0.1:4100" });

  test("on_with_the_extra_sites_listed", () => {
    const sb = settleSandbox(proved(), { started: true, loosened: [], sites: ["example.com"] });
    expect((sandboxNotice(sb) as { details: unknown }).details).toEqual({ harness: "claudeCode", state: "on", sites: ["example.com"], unconfined: false });
  });

  test("loosened_is_not_on_and_names_setting_and_file", () => {
    const sb = settleSandbox(proved(), { started: true, loosened: [{ setting: "sandbox.filesystem.allowWrite", values: ["/x"], from: [USER] }], sites: ["example.com"] });
    expect(sb.state).toBe("unavailable");
    expect(sb.reason).toBe("loosened");
    const details = (sandboxNotice(sb) as { details: Record<string, unknown> }).details;
    expect(details.detail).toBe(`loosened by your Claude settings: sandbox.filesystem.allowWrite (/x) in ${USER}`);
    expect(details.loosened).toEqual([{ setting: "sandbox.filesystem.allowWrite", values: ["/x"], from: [USER] }]);
    // Bash stays confined (only wider): no unconfined residual; commands that skip it are.
    expect(details.unconfined).toBe(false);
    expect(unconfinedBash(settleSandbox(proved(), { started: true, loosened: [{ setting: "sandbox.excludedCommands", values: ["docker"], from: [USER] }], sites: [] }))).toBe(true);
  });

  test("skipped_commands_are_unconfined_whatever_the_reason (review O6)", () => {
    const docker = { started: true, loosened: [{ setting: "sandbox.excludedCommands", values: ["docker"], from: [USER] }], sites: [] };
    for (const proof of ["refused", "unreached"] as const) {
      const sb = instanceSandbox({ setting: true, os: "darwin", underProfile: false, probe: { enabled: true, proof }, finServer: "/x.sock" });
      expect(unconfinedBash(sb)).toBe(false);
      expect(unconfinedBash(settleSandbox(sb, docker))).toBe(true);
    }
  });

  test("not_started_at_the_session_says_so_whatever_the_probe_proved", () => {
    const sb = settleSandbox(proved(), { started: false, reason: "socat not installed", loosened: [], sites: [] });
    expect([sb.state, sb.reason, sb.detail, unconfinedBash(sb)]).toEqual(["unavailable", "notStarting", "socat not installed", true]);
  });

  test("unchecked_never_claims_on: no readable answer", () => {
    const sb = settleSandbox(proved(), undefined);
    expect([sb.state, sb.reason]).toEqual(["unavailable", "unchecked"]);
  });

  test("an_unproven_instance_keeps_its_reason_and_lists_what_was_loosened", () => {
    const unproven = instanceSandbox({ setting: true, os: "linux", underProfile: false, probe: { enabled: true }, finServer: "tcp:127.0.0.1:4100" });
    const sb = settleSandbox(unproven, { started: true, loosened: [{ setting: "sandbox.excludedCommands", values: ["docker"], from: [USER] }], sites: [] });
    expect([sb.state, sb.reason]).toEqual(["unavailable", "unproven"]);
    expect(sb.loosened).toHaveLength(1);
  });

  test("a_pass_without_the_canary_is_unproven (review S4): never on", () => {
    const sb = instanceSandbox({ setting: true, os: "darwin", underProfile: false, probe: { enabled: true, proof: "pass" }, finServer: "/x.sock" });
    expect([sb.state, sb.reason, unconfinedBash(sb)]).toEqual(["unavailable", "unproven", true]);
  });

  test("canary_read_is_read_open (#189): never on, the unconfined residual named", () => {
    const sb = instanceSandbox({ setting: true, os: "darwin", underProfile: false, probe: { enabled: true, proof: "readable" }, finServer: "/x.sock" });
    expect([sb.state, sb.reason, unconfinedBash(sb)]).toEqual(["unavailable", "readOpen", true]);
    expect((sandboxNotice(sb) as { details: Record<string, unknown> }).details).toMatchObject({ state: "unavailable", reason: "readOpen", unconfined: true, residual: "am-qb-bash-unconfined" });
  });

  test("reopened_reads_are_unconfined (#189): a user's allowRead beyond Finisher's holes", () => {
    const sb = settleSandbox(proved(), { started: true, loosened: [{ setting: "sandbox.filesystem.allowRead", values: ["/u/.ssh"], from: [USER] }], sites: [] });
    expect([sb.state, sb.reason, unconfinedBash(sb)]).toEqual(["unavailable", "loosened", true]);
  });

  test("ignored_rules_are_read_open (review S2): never on, the residual named, whatever else held", () => {
    const sb = settleSandbox(proved(), { started: true, loosened: [], sites: [], ignored: ["/srv/d/**"] });
    expect([sb.state, sb.reason, unconfinedBash(sb)]).toEqual(["unavailable", "readOpen", true]);
    expect(sb.detail).toMatch(/ignores 1 of Finisher's Read deny rules: \/srv\/d\/\*\*/);
  });

  test("ignored_rules_keep_a_refusal_or_cut_off_fin (re-check 6): the reason kept, the rules listed", () => {
    for (const proof of ["refused", "unreached"] as const) {
      const sb = instanceSandbox({ setting: true, os: "darwin", underProfile: false, probe: { enabled: true, proof, canary: true }, finServer: "/x.sock" });
      const got = settleSandbox(sb, { started: true, loosened: [], sites: [], ignored: ["/srv/d/**"] });
      expect([got.state, got.reason, got.ignored]).toEqual(["unavailable", sb.reason, ["/srv/d/**"]]);
      // A refused Bash reads nothing; a confined one with fin cut off reads what the dropped rules left open.
      expect(unconfinedBash(got)).toBe(proof === "unreached");
    }
  });

  test("no_keys_no_check: the notice stays what the start said", () => {
    const off = instanceSandbox({ setting: false, os: "linux", underProfile: false });
    expect(settleSandbox(off, { started: true, loosened: [], sites: [] })).toBe(off);
  });
});

describe("a direct Linux session with Claude Code's sandbox gets the agent listener (#296 Q2)", () => {
  test.skipIf(process.platform !== "linux")("listenerFor picks the TCP listener for a direct session; otherwise the local socket", async () => {
    const off = withAgent({ kind: "disabled", reason: "profileNotReady" });
    await within(openSessionSandbox(SESSION, "claudeCode", deps(off, true, (h) => h === "claudeCode")), (box) => {
      expect(box.mode).toBe("direct");
      expect(box.env.FIN_SERVER).toBe("tcp:127.0.0.1:4711");
    });
    await within(openSessionSandbox(SESSION, "claudeCode", deps(off, true, () => false)), (box) => {
      expect(box.env.FIN_SERVER).toBe(join(tmp, "data", "run", "fin.sock"));
    });
  });

  test("a_listener_that_fails_falls_back_to_the_socket (review O10): the session opens; never refused for the sandbox", async () => {
    const warned: string[] = [];
    const d = { localEndpoint: "/run/fin.sock", agentListener: () => Promise.reject(new Error("bind failed")), listenerFor: () => true, log: (m: string) => warned.push(m) };
    expect(await directServer(d, "claudeCode", "linux")).toEqual({ env: "/run/fin.sock", fin: undefined });
    expect(warned.join("\n")).toMatch(/agent listener.*bind failed/);
  });

  test.skipIf(WIN)("macos_direct_socket_is_canonical (review O9): the path allowUnixSockets names is the one fin binds", async () => {
    const real = join(tmp, "real-run");
    mkdirSync(real);
    symlinkSync(real, join(tmp, "link-run"));
    const got = await directServer({ localEndpoint: join(tmp, "link-run", "fin.sock") }, "claudeCode", "darwin");
    expect(got.env).toBe(join(real, "fin.sock"));
  });
});
