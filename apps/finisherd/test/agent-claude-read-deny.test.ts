// Claude Code's `Read` deny rules for an unconfined CLI (#189, owner 2026-11-28, option (a)
// widened): generated from the `agent` profile's deny-read list minus the CLI home (the
// unconfined guard's roots), each path in every spelling the CLI may match (as given, resolved,
// NFC and NFD, and macOS's `/var`, `/tmp`, `/etc` aliases), as `Read(//p)` and `Read(//p/**)`;
// the session's own folders `Bash` needs are holes (`sandbox.filesystem.allowRead`). Pure: no
// CLI runs here (the real CLI's evidence is in spec 7 §8.6.4).
import type { FinError, Session } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import { sandboxKeys } from "../src/agent/claude/bash-sandbox.ts";
import { checkSettings, type LaunchContext, launchPlan } from "../src/agent/claude/launch.ts";
import type { ProbeResult } from "../src/agent/claude/probe-types.ts";
import { probeFlagsHash, probeReadDeny } from "../src/agent/claude/probe.ts";
import { claudeReadDeny, pathSpellings, sessionReadDenyPaths, writableHoles } from "../src/agent/claude/read-deny.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";

const caught = (f: () => unknown): FinError => {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a failure");
};

/** `ps` and each through macOS's data volume (review B1). */
const data = (ps: string[]) => [...ps, ...ps.map((p) => `/System/Volumes/Data${p}`)];

describe("path spellings", () => {
  test("macos_aliases: /var, /tmp and /etc each with and without /private", () => {
    expect(pathSpellings("/private/var/folders/x/data", "darwin")).toEqual(data(["/private/var/folders/x/data", "/var/folders/x/data"]));
    expect(pathSpellings("/tmp/d", "darwin")).toEqual(data(["/tmp/d", "/private/tmp/d"]));
    expect(pathSpellings("/etc", "darwin")).toEqual(data(["/etc", "/private/etc"]));
    // Only whole components: `/variable` is no alias of anything.
    expect(pathSpellings("/variable/x", "darwin")).toEqual(data(["/variable/x"]));
  });

  test("macos_data_volume (review B1): every path also through /System/Volumes/Data, and back", () => {
    expect(pathSpellings("/Users/u/.ssh", "darwin")).toEqual(["/Users/u/.ssh", "/System/Volumes/Data/Users/u/.ssh"]);
    // A path given through the firmlink is also spelt without it (and its /private alias).
    expect(pathSpellings("/System/Volumes/Data/private/var/d", "darwin")).toEqual(["/System/Volumes/Data/private/var/d", "/private/var/d", "/var/d", "/System/Volumes/Data/var/d"]);
    expect(pathSpellings("/system/volumes/data/Users/u", "darwin")).toContain("/Users/u");
    // `/System/Volumes/Database` is no firmlink.
    expect(pathSpellings("/System/Volumes/Database/x", "darwin")).toEqual(["/System/Volumes/Database/x", "/System/Volumes/Data/System/Volumes/Database/x"]);
    expect(pathSpellings("/Users/u/.ssh", "linux")).toEqual(["/Users/u/.ssh"]);
  });

  test("no_aliases_off_macos", () => {
    expect(pathSpellings("/var/lib/fin", "linux")).toEqual(["/var/lib/fin"]);
  });

  test("nfc_and_nfd: a decomposable name is spelt both ways", () => {
    const nfc = "/Users/u/caf\u00e9";
    expect(pathSpellings(nfc, "darwin")).toEqual([nfc, nfc.normalize("NFD"), `/System/Volumes/Data${nfc}`, `/System/Volumes/Data${nfc}`.normalize("NFD")]);
  });
});

describe("the rules", () => {
  test("each_root_as_itself_and_everything_under_it, every spelling, deduplicated", () => {
    const d = claudeReadDeny({ roots: ["/private/var/d/data", "/var/d/data", "/Users/u/.ssh"], holes: ["/private/var/d/data/agents/S/tmp"] }, "darwin");
    const both = (p: string) => [`Read(/${p})`, `Read(/${p}/**)`];
    expect(d.rules).toEqual([
      ...both("/private/var/d/data"),
      ...both("/var/d/data"),
      ...both("/System/Volumes/Data/private/var/d/data"),
      ...both("/System/Volumes/Data/var/d/data"),
      ...both("/Users/u/.ssh"),
      ...both("/System/Volumes/Data/Users/u/.ssh"),
    ]);
    expect(d.allowRead).toEqual(data(["/private/var/d/data/agents/S/tmp", "/var/d/data/agents/S/tmp"]));
  });

  test("linux: as given only, a file root too (`~/.netrc`)", () => {
    const d = claudeReadDeny({ roots: ["/srv/data", "/home/u/.netrc"], holes: [] }, "linux");
    expect(d.rules).toEqual(["Read(//srv/data)", "Read(//srv/data/**)", "Read(//home/u/.netrc)", "Read(//home/u/.netrc/**)"]);
    expect(d.allowRead).toEqual([]);
  });

  test("windows: the CLI's //c/ form", () => {
    expect(claudeReadDeny({ roots: ["C:\\Users\\u\\.ssh"], holes: [] }, "win32").rules).toEqual(["Read(//c/Users/u/.ssh)", "Read(//c/Users/u/.ssh/**)"]);
  });

  test("brackets_are_literal: ( ) [ as one-character classes", () => {
    expect(claudeReadDeny({ roots: ["/Users/u (x)/data"], holes: [] }, "linux").rules[0]).toBe("Read(//Users/u [(]x[)]/data)");
  });

  test("unspellable_refuses: fail closed with the reason", () => {
    const e = caught(() => claudeReadDeny({ roots: ["/srv/a\\b"], holes: [] }, "linux"));
    expect(e.code).toBe("PROVIDER_UNAVAILABLE");
    expect(e.details).toMatchObject({ harness: "claudeCode", reason: "readDenyUnwritable" });
    expect(caught(() => claudeReadDeny({ roots: ["\\\\server\\share\\data"], holes: [] }, "win32")).details).toMatchObject({ reason: "readDenyUnwritable" });
    expect(caught(() => claudeReadDeny({ roots: ["relative/data"], holes: [] }, "linux")).code).toBe("PROVIDER_UNAVAILABLE");
  });

  test("holes_with_glob_characters_refuse_only_when_written (review S3; re-check 5)", () => {
    // The rules alone never need the holes: no refusal for them.
    const d = claudeReadDeny({ roots: ["/d"], holes: ["/d/a[b]/tmp"] }, "linux");
    expect(d.allowRead).toEqual(["/d/a[b]/tmp"]);
    for (const hole of ["/d/a[b]/tmp", "/d/a]b/tmp", "/d/a*/tmp", "/d/a?/tmp"]) {
      const e = caught(() => writableHoles([hole]));
      expect(e.details).toMatchObject({ reason: "readDenyUnwritable" });
      expect(e.fix).toMatch(/\[, \], \* or \?/);
    }
    // Parentheses are literal there.
    expect(writableHoles(["/d/a (b)/tmp"])).toEqual(["/d/a (b)/tmp"]);
  });

  test("no_roots_no_rules", () => {
    expect(claudeReadDeny({ roots: [], holes: ["/x"] }, "linux")).toEqual({ rules: [], allowRead: ["/x"] });
  });
});

describe("the session's paths", () => {
  test("from_the_unconfined_guard: its roots; the shell's own folders as holes", () => {
    const guard = { roots: ["/srv/data", "/home/u/.ssh"], read: ["/srv/data/agents/S/tmp"], write: [], dirs: [], shell: ["/srv/data/agents/S/credential.json", "/srv/data/agents/S/tmp"] };
    expect(sessionReadDenyPaths({ unconfined: guard })).toEqual({ roots: guard.roots, holes: guard.shell });
  });

  test("cli_tmp (#189, judge 2026-11-29): its parent is no Read deny rule, but the shell's denyRead; its own folder a hole to read and write", () => {
    const cliTmp = { parent: ["/t/fin-cli-ab"], own: ["/t/fin-cli-ab/S"] };
    const guard = { roots: ["/srv/data", "/t/fin-cli-ab"], read: ["/t/fin-cli-ab/S"], write: ["/t/fin-cli-ab/S"], dirs: [], shell: ["/srv/data/agents/S/tmp", "/t/fin-cli-ab/S"], cliTmp };
    const p = sessionReadDenyPaths({ unconfined: guard });
    expect(p).toEqual({ roots: ["/srv/data"], holes: guard.shell, shellDeny: cliTmp.parent, shellWrite: cliTmp.own });
    const d = claudeReadDeny(p, "linux");
    expect(d.rules.some((r) => r.includes("fin-cli-ab"))).toBe(false);
    expect(d.denyRead).toEqual(["/t/fin-cli-ab"]);
    expect(d.allowWrite).toEqual(["/t/fin-cli-ab/S"]);
    expect(d.allowRead).toContain("/t/fin-cli-ab/S");
  });

  test("no_guard_refuses (review S4): an unconfined instance never starts without its denies", () => {
    for (const rule of [undefined, {}]) expect(caught(() => sessionReadDenyPaths(rule)).details).toMatchObject({ harness: "claudeCode", reason: "readDenyUnwritable" });
  });
});

describe("in the instance's settings", () => {
  const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
  const session = { id: SID, harness: "claudeCode" } as Session;
  const PROBE: ProbeResult = { version: "2.1.330", permissionPath: "stdio", tools: [], models: [], capabilities: [] };
  const TMP = `/Users/x/data/agents/${SID}/tmp`;
  const spec: SessionSpec = { sessionId: SID, projectId: "P1", model: "default", role: "editor", mode: "draft", system: "role", cwd: `/Users/x/P/workspace/${SID}`, env: { TMPDIR: TMP }, providerRef: null, tools: ["fin", "Read", "Bash"] };
  const plan = (c: Partial<LaunchContext> = {}) => launchPlan(session, spec, PROBE, "darwin", { binary: "/opt/claude", remainingMoneyMicros: null, planSignIn: true, cliTmp: `/t/fin-cli-ab/${SID}`, ...c });
  const settings = (p: ReturnType<typeof plan>) => JSON.parse(p.files.find((f) => f.path.endsWith("claude.json"))!.body) as { permissions: { deny?: string[] }; sandbox?: { filesystem?: { allowRead: string[] } } };
  const deny = claudeReadDeny({ roots: ["/Users/x/data", "/Users/x/.ssh"], holes: [TMP, `/Users/x/data/agents/${SID}/credential.json`] }, "darwin");
  const keys = sandboxKeys("darwin", "/run/fin.sock")!;

  test("glob_holes_refuse_with_the_keys_only (re-check 5)", () => {
    const odd = claudeReadDeny({ roots: ["/Users/x/data"], holes: ["/Users/x/data/a[1]/tmp"] }, "darwin");
    expect(settings(plan({ readDeny: odd })).permissions.deny).toEqual(odd.rules);
    expect(caught(() => plan({ readDeny: odd, sandbox: keys })).details).toMatchObject({ reason: "readDenyUnwritable" });
  });

  test("cli_tmp_in_the_shell_settings (#189): denyRead its parent, allowWrite its own folder, with the keys only", () => {
    const d = claudeReadDeny({ roots: ["/Users/x/data"], holes: ["/t/fin-cli-ab/S"], shellDeny: ["/t/fin-cli-ab"], shellWrite: ["/t/fin-cli-ab/S"] }, "darwin");
    const s = settings(plan({ readDeny: d, sandbox: keys }));
    expect(s.sandbox?.filesystem).toEqual({ allowRead: d.allowRead, denyRead: d.denyRead, allowWrite: d.allowWrite });
    expect(checkSettings(s)).toEqual(s);
    expect(settings(plan({ readDeny: d })).sandbox).toBeUndefined();
  });

  test("claude_code_tmpdir_is_the_cli_tmp (#189): not the session's TMPDIR", () => {
    expect(plan({ cliTmp: "/t/fin-cli-ab/S" }).env.CLAUDE_CODE_TMPDIR).toBe("/t/fin-cli-ab/S");
  });

  test("rules_in_deny_holes_with_the_sandbox_keys", () => {
    const s = settings(plan({ readDeny: deny, sandbox: keys }));
    expect(s.permissions.deny).toEqual(deny.rules);
    expect(s.sandbox?.filesystem).toEqual({ allowRead: deny.allowRead });
    expect(checkSettings(s)).toEqual(s);
  });

  test("no_sandbox_keys_rules_only: Read, Glob and Grep refused still (Windows, the setting off)", () => {
    const s = settings(plan({ readDeny: deny }));
    expect(s.permissions.deny).toEqual(deny.rules);
    expect(s.sandbox).toBeUndefined();
  });

  test("with_withheld_frames_both_rule_sets", () => {
    const s = settings(plan({ readDeny: deny, framesWithheld: { workspaces: [spec.cwd] } }));
    expect(s.permissions.deny!.slice(-deny.rules.length)).toEqual(deny.rules);
    expect(s.permissions.deny!.length).toBeGreaterThan(deny.rules.length);
  });

  test("none_unconfined_none_written: launches as before", () => {
    expect(settings(plan()).permissions.deny).toBeUndefined();
  });

  test("holes_without_a_deny_never_validate", () => {
    const s = settings(plan({ readDeny: deny, sandbox: keys }));
    const { deny: _d, ...permissions } = s.permissions;
    expect(caught(() => checkSettings({ ...s, permissions })).details).toMatchObject({ issue: "holesWithoutDeny" });
  });

  test("probe_flags_hash_differs_with_the_read_denies: every version is proved again with its canary", () => {
    expect(probeFlagsHash("darwin", { mode: "auto", readDeny: true })).not.toBe(probeFlagsHash("darwin", { mode: "auto" }));
    const k = sandboxKeys("darwin", "/fin/server.sock")!;
    expect(probeFlagsHash("darwin", { mode: "auto", bashSandboxKeys: k, readDeny: true })).not.toBe(probeFlagsHash("darwin", { mode: "auto", bashSandboxKeys: k }));
  });

  test("the_probe_denies_its_server_data: its own folders the holes, the canary's folder not one", () => {
    const dirs = sessionDirs("/private/var/d/data/agents", "host-1", "darwin");
    expect(probeReadDeny(dirs, "darwin").roots).toEqual(["/private/var/d/data"]);
    const p = probeReadDeny(dirs, "darwin", ["/private/var/d/data", "/Volumes/D/data"]);
    expect(p.roots).toEqual(["/private/var/d/data", "/Volumes/D/data"]);
    expect(p.holes).toEqual([dirs.credential, dirs.settings, dirs.tmp, dirs.provider, dirs.git]);
    expect(p.holes).not.toContain(dirs.dir);
    // Re-check 4: the holes in both spellings, given and resolved, as a session's are.
    expect(probeReadDeny(dirs, "darwin", undefined, ["/Volumes/D/data/agents/host-1/tmp"]).holes).toEqual([...p.holes, "/Volumes/D/data/agents/host-1/tmp"]);
  });
});
