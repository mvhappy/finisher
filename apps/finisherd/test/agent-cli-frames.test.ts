// `agents.frames` for the CLI harnesses (#365; agent spec §4.4–§4.6): with frames withheld for
// the session's project, Claude Code's settings deny `Read` of image files under the session's
// workspace and `workspace/shared/`, Codex runs with `view_image` disabled whatever its feature
// row says, and both are told why with the built-in loop's reason; with frames sent, both launch
// exactly as before. Launch level only: no CLI runs and nothing signs in.
import { readFileSync } from "node:fs";
import type { FinError, Session } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import { FRAMES_WITHHELD, FRAMES_WITHHELD_WHY } from "../src/agent/builtin/tool-images.ts";
import { checkSettings, type LaunchContext, launchPlan } from "../src/agent/claude/launch.ts";
import type { ProbeResult } from "../src/agent/claude/probe-types.ts";
import { probeFlagsHash } from "../src/agent/claude/probe.ts";
import { claudeFrameRules, FRAMES_CLI_NOTE, IMAGE_EXTENSIONS } from "../src/agent/cli/frames.ts";
import { type CodexLaunch, codexLaunch, disabledFeatures, threadResumeParams } from "../src/agent/codex/launch.ts";
import type { CodexProbe } from "../src/agent/codex/probe-types.ts";
import { sessionEnv } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";

type Os = "linux" | "darwin" | "win32";

const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const EDITOR = ["fin", "Read", "Write", "Grep", "Edit", "Bash", "Glob"];
const PROMPT = "You are Finisher's editor. ROLE-PROMPT-MARKER";
const ROOT: Record<Os, string> = { linux: "/srv/data/agents", darwin: "/Users/x/data/agents", win32: "C:\\data\\agents" };
const PROJECT: Record<Os, string> = { linux: "/p/P", darwin: "/Users/x/P", win32: "C:\\p\\P" };
const CWD: Record<Os, string> = { linux: `/p/P/workspace/${SID}`, darwin: `/Users/x/P/workspace/${SID}`, win32: `C:\\p\\P\\workspace\\${SID}` };
const caught = (f: () => unknown): FinError => {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a failure");
};
const ALL_EXT = IMAGE_EXTENSIONS.flatMap((e) => [e, e.toUpperCase()]);
/** The rules for one folder in the form the CLI matches (`//` + its absolute path). */
const rulesFor = (dir: string) => ALL_EXT.map((e) => `Read(/${dir}/**/*.${e})`);

describe("the frames note", () => {
  test("cli_note_gives_the_built_in_loops_reason", () => {
    // The built-in loop's per-result note is unchanged byte for byte, and the CLIs' note gives the same reason.
    expect(FRAMES_WITHHELD).toBe(
      "No frame of this result is shown: the owner's setting stops rendered frames reaching the model provider. Work from non-pixel evidence (fin view, fin probe, captions).",
    );
    expect(FRAMES_WITHHELD.endsWith(FRAMES_WITHHELD_WHY)).toBe(true);
    expect(FRAMES_CLI_NOTE).toContain(FRAMES_WITHHELD_WHY);
  });

  test("image_extensions_are_what_claude_codes_read_shows_as_images", () => {
    // Claude Code 2.1.332's Read shows these as images (its own set); `fin look` writes `png`.
    expect([...IMAGE_EXTENSIONS]).toEqual(["png", "jpg", "jpeg", "gif", "webp"]);
  });
});

describe("Claude Code: frame rules", () => {
  test("posix_rules_cover_the_workspace_and_shared", () => {
    expect(claudeFrameRules([`/p/P/workspace/${SID}`], "linux")).toEqual([...rulesFor(`/p/P/workspace/${SID}`), ...rulesFor("/p/P/workspace/shared")]);
  });

  test("each_spelling_once", () => {
    // As given and as resolved (a link on the way): both, each once, in order.
    const rules = claudeFrameRules([`/p/P/workspace/${SID}`, `/real/P/workspace/${SID}`, `/p/P/workspace/${SID}/`], "darwin");
    expect(rules).toEqual([...rulesFor(`/p/P/workspace/${SID}`), ...rulesFor("/p/P/workspace/shared"), ...rulesFor(`/real/P/workspace/${SID}`), ...rulesFor("/real/P/workspace/shared")]);
  });

  test("windows_drive_paths_in_the_clis_posix_form", () => {
    // Claude Code matches a Windows path as `/c/…` (drive in lower case, forward slashes).
    expect(claudeFrameRules([`C:\\p\\P\\workspace\\${SID}`], "win32")).toEqual([...rulesFor(`/c/p/P/workspace/${SID}`), ...rulesFor("/c/p/P/workspace/shared")]);
  });

  test("glob_and_rule_characters_in_a_path_are_literal", () => {
    // `(`/`)` as the CLI's own hint spells them, glob characters as one-character classes.
    const [first] = claudeFrameRules([`/m/My (2024) [A] *x?{y}/workspace/${SID}`], "linux");
    expect(first).toBe(`Read(//m/My [(]2024[)] [[]A] [*]x[?][{]y[}]/workspace/${SID}/**/*.png)`);
  });

  test("unwritable_paths_refuse_the_instance", () => {
    // Fail closed: a path the rules cannot spell starts no instance with frames withheld.
    for (const [ws, os] of [
      [`\\\\nas\\share\\P\\workspace\\${SID}`, "win32"],
      [`/p/a\\b/workspace/${SID}`, "linux"],
      [`/p/a\nb/workspace/${SID}`, "linux"],
      [`p/P/workspace/${SID}`, "linux"],
      [`/p/P/../Q/workspace/${SID}`, "linux"],
    ] as const) {
      expect(caught(() => claudeFrameRules([ws], os))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "framesRuleUnwritable" } });
    }
    expect(caught(() => claudeFrameRules([], "linux")).code).toBe("PROVIDER_UNAVAILABLE");
  });
});

describe("Claude Code: launch with frames withheld or sent", () => {
  const session = { id: SID, harness: "claudeCode" } as Session;
  const PROBE: ProbeResult = { version: "2.1.321", permissionPath: "stdio", tools: [], models: [], capabilities: [] };
  const TMP: Record<Os, string> = { linux: `/srv/data/agents/${SID}/tmp`, darwin: `/Users/x/data/agents/${SID}/tmp`, win32: `C:\\data\\agents\\${SID}\\tmp` };
  const spec = (os: Os): SessionSpec => ({ sessionId: SID, projectId: "P1", model: "default", role: "editor", mode: "draft", system: PROMPT, cwd: CWD[os], env: { TMPDIR: TMP[os] }, providerRef: null, tools: EDITOR });
  const plan = (os: Os, c: Partial<LaunchContext> = {}) => launchPlan(session, spec(os), PROBE, os, { binary: "/opt/claude", remainingMoneyMicros: null, planSignIn: true, ...c });
  const body = (p: ReturnType<typeof plan>, name: string) => p.files.find((f) => f.path.endsWith(name))!.body;
  const permissions = (p: ReturnType<typeof plan>) => (JSON.parse(body(p, "claude.json")) as { permissions: Record<string, unknown> }).permissions;
  const withheld = (os: Os): Partial<LaunchContext> => ({ framesWithheld: { workspaces: [CWD[os]] } });

  test.each(["linux", "darwin", "win32"] as const)("sent_launches_as_before (%s)", (os) => {
    const p = plan(os);
    expect(permissions(p).deny).toBeUndefined();
    expect(body(p, "role.md")).toBe(PROMPT);
  });

  test.each(["linux", "darwin", "win32"] as const)("withheld_denies_image_reads_and_says_why (%s)", (os) => {
    const p = plan(os, withheld(os));
    expect(permissions(p).deny).toEqual(claudeFrameRules([CWD[os]], os));
    expect(body(p, "role.md")).toBe(`${PROMPT}\n\n${FRAMES_CLI_NOTE}`);
    // The argv is the sent launch's: the rules ride in the settings file, the note in the role file.
    expect(p.argv).toEqual(plan(os).argv);
    expect(p.tools).toEqual(plan(os).tools);
  });

  test("withheld_in_both_modes", () => {
    // Auto mode keeps no `ask` list (no hybrid rules); a `deny` rule is decided before the classifier.
    expect(permissions(plan("linux", withheld("linux")))).toEqual({ defaultMode: "auto", blockWritesOutsideWorkingDirectories: true, deny: claudeFrameRules([CWD.linux], "linux") });
    const manual = permissions(plan("linux", { ...withheld("linux"), mode: "manual" }));
    expect(manual.ask).toEqual(["Read", "Edit", "Write", "Glob", "Grep", "Bash", "Skill"]);
    expect(manual.deny).toEqual(claudeFrameRules([CWD.linux], "linux"));
  });

  test("settings_hold_deny_to_read_rules", () => {
    const good = JSON.parse(body(plan("linux", withheld("linux")), "claude.json")) as { permissions: Record<string, unknown> };
    expect(checkSettings(good)).toEqual(good);
    // Only `Read(//…)` rules: a deny of a whole tool would beat every allow of it.
    for (const deny of [["Bash"], ["Read"], ["mcp__finisher__approve"], ["Edit(//p/**)"], [""], ["Read(relative/*.png)"]]) {
      expect(caught(() => checkSettings({ ...good, permissions: { ...good.permissions, deny } })).code).toBe("INTERNAL");
    }
  });

  test("probe_flags_hash_differs_when_withheld", () => {
    // The probe vouches for a settings file carrying the rules (its canary shows it was applied).
    expect(probeFlagsHash("linux", { mode: "auto", framesWithheld: true })).not.toBe(probeFlagsHash("linux", { mode: "auto" }));
    expect(probeFlagsHash("win32", { mode: "manual", framesWithheld: true })).not.toBe(probeFlagsHash("win32", { mode: "manual" }));
  });
});

describe("Codex: launch with frames withheld or sent", () => {
  const session = { id: SID, harness: "codex" } as Session;
  const PROBE: CodexProbe = { version: "0.167.0", mode: "auto", finServer: "socket", codexSandbox: "ok", models: [] };
  const COMMITTED = readFileSync(new URL("../../../vendor/codex/0.167.0/features.txt", import.meta.url), "utf8");
  const PARENT: Record<Os, NodeJS.ProcessEnv> = {
    linux: { PATH: "/usr/bin:/bin", LANG: "C.UTF-8", HOME: "/home/u", SHELL: "/bin/zsh" },
    darwin: { PATH: "/usr/bin:/bin", LANG: "en_US.UTF-8", HOME: "/Users/u", SHELL: "/bin/zsh" },
    win32: { Path: "C:\\Windows\\System32", USERPROFILE: "C:\\Users\\u", SystemRoot: "C:\\Windows" },
  };
  const spec = (os: Os): SessionSpec => ({
    sessionId: SID,
    projectId: "P1",
    model: "m",
    role: "editor",
    mode: "draft",
    system: PROMPT,
    cwd: CWD[os],
    env: sessionEnv({ session, server: os === "win32" ? "\\\\.\\pipe\\finisher" : "/run/fin.sock", projectDir: PROJECT[os], dirs: sessionDirs(ROOT[os], SID, os), parent: PARENT[os], platform: os }),
    providerRef: null,
    tools: EDITOR,
  });
  const launch = (os: Os, framesWithheld?: true, features?: string): CodexLaunch =>
    codexLaunch(session, spec(os), { ...PROBE, finServer: os === "win32" ? "pipe" : "socket" }, os, { binary: "/opt/codex", mode: "auto", ...(framesWithheld === undefined ? {} : { framesWithheld }), ...(features === undefined ? {} : { features }) });
  const disables = (argv: readonly string[]) => argv.flatMap((a, i) => (argv[i - 1] === "--disable" ? [a] : []));
  /** `features.txt` with `view_image`'s default set to `v`, or its row removed. */
  const viewImage = (v: "true" | "false" | null) =>
    COMMITTED.split("\n")
      .filter((l) => v !== null || !l.startsWith("view_image "))
      .map((l) => (l.startsWith("view_image ") ? l.replace(/(true|false)\s*$/, v!) : l))
      .join("\n");

  test.each(["linux", "darwin", "win32"] as const)("sent_launches_as_before (%s)", (os) => {
    const l = launch(os);
    expect(l.startParams.developerInstructions).toBe(PROMPT);
    // O9 (owner, open): the pin's `view_image` row is `off` for every session already.
    expect(disables(l.argv)).toContain("view_image");
  });

  test.each(["linux", "darwin", "win32"] as const)("withheld_disables_view_image_and_says_why (%s)", (os) => {
    const l = launch(os, true);
    expect(disables(l.argv)).toContain("view_image");
    expect(l.disabledFeatures).toContain("view_image");
    expect(l.startParams.developerInstructions).toBe(`${PROMPT}\n\n${FRAMES_CLI_NOTE}`);
    // A resumed thread is told again.
    expect(threadResumeParams(l, "t1").developerInstructions).toBe(`${PROMPT}\n\n${FRAMES_CLI_NOTE}`);
    // Nothing else changes.
    expect(l.argv).toEqual(launch(os).argv);
  });

  test("withheld_disables_view_image_whatever_its_row_says", () => {
    // A default-off row is still `--disable`d (it outranks the user's `config.toml`), so the
    // instance check reads it back off; whatever O9 decides for sessions that send frames.
    const off = viewImage("false");
    expect(disables(launch("linux", undefined, off).argv)).not.toContain("view_image");
    expect(disables(launch("linux", true, off).argv)).toContain("view_image");
    expect(disabledFeatures(off, { commands: true, mode: "auto", framesWithheld: true })).toContain("view_image");
    expect(disabledFeatures(off, { commands: true, mode: "auto" })).not.toContain("view_image");
  });

  test("withheld_with_no_view_image_row_refuses", () => {
    // A pin with no such row cannot prove the tool off: fail closed.
    const none = viewImage(null);
    expect(disables(launch("linux", undefined, none).argv)).not.toContain("view_image");
    expect(caught(() => launch("linux", true, none))).toMatchObject({ code: "INTERNAL" });
  });
});
