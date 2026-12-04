// The console's `plugin` and `registry` commands (plan 8A Task 12b): the install flow (plan →
// printed with its risks → `y` → install with a challenge code the console fetches itself), the typed id for
// third-party code, a registry's root typed back (never trusted on first use), updates that show
// what they widen, downgrades, ambiguity questions, and the terminal gate. A real server (in
// this process), real registries built by `fin-node`'s test hooks, and a scripted person.
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Listing, VersionInfo } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { runConsole } from "../src/console/main.ts";
import { infoLines, listingLines } from "../src/console/plugin-render.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer } from "./support/agent-server.ts";
import { person } from "./support/person.ts";
import { type RunningServer, startServer } from "./support/ndjson-client.ts";
import { currentSandboxStatus } from "../src/sandbox/status.ts";

/** Whether this host confines plugins (7C's `plugin` profile in `READY` and enforced, sp8b Task 16). */
const CONFINED = currentSandboxStatus().plugin.kind === "enforced";

const hooks = testHooks!;
const MAIN = fileURLToPath(new URL("../src/main.ts", import.meta.url));
const ID = "@acme/tool";
const NET = { perm: "net", origins: ["https://api.example.org"] };
const code = (version: string, permissions: object[] = [{ perm: "project:read" }], id = ID) => ({ id, version, kind: "code", permissions });

let tmp: string;
let serverData: string;
let server: RunningServer | AgentServer | undefined;
let built = 0;

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = mkdtempSync(join(tmpdir(), "fd-cp-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

function env(): NodeJS.ProcessEnv {
  const { DO_NOT_TRACK: _d, FIN_DIAGNOSTICS: _f, FIN_TRAINING: _t, FIN_SERVER_DATA: _s, ...rest } = process.env;
  return rest;
}

interface Built {
  readonly dir: string;
  readonly keys: string;
  readonly rootSha256: string;
}

function registry(spec: object): Built {
  const dir = join(tmp, `registry-${++built}`);
  const keys = join(tmp, `keys-${built}`);
  const r = JSON.parse(hooks.buildRegistry(dir, keys, JSON.stringify(spec))) as { rootSha256: string };
  return { dir, keys, rootSha256: r.rootSha256 };
}
const publish = (r: Built, spec: object) => hooks.publishToRegistry(r.dir, r.keys, JSON.stringify(spec));

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };

async function run(argv: string[], prompt: Prompt = person()): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const exit = await runConsole([...argv, "--server-data", serverData], {
    prompt,
    output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) },
  });
  return { code: exit, out, err };
}

function spawned(argv: string[]): Promise<{ code: number | null; out: string; err: string }> {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [MAIN, ...argv, "--server-data", serverData], { stdio: ["pipe", "pipe", "pipe"], env: env() });
    let out = "";
    let err = "";
    child.stdout.setEncoding("utf8").on("data", (d: string) => (out += d));
    child.stderr.setEncoding("utf8").on("data", (d: string) => (err += d));
    child.stdin.end("yes\nyes\nyes\n");
    // `close`: after the pipes drained, so the last stderr chunk is in `err`.
    child.once("close", (c) => resolve({ code: c, out, err }));
  });
}

/**
 * A fresh server in this process (its own server data, socket and console key): these tests check
 * the console's commands against a server, not the server's process, and a spawned one costs ~1
 * CPU-s to load the server graph per test. The terminal gate's children are consoles, not servers:
 * they reach this one through its socket. On Windows the server is spawned: it takes native state
 * the process keeps after its stop (the ACL broker's handles, the token's and threads' DACLs).
 */
async function start(): Promise<void> {
  if (process.platform === "win32") {
    server = await startServer(serverData, 20_000, env());
    return;
  }
  const s = new AgentServer(serverData);
  s.quietStdout = true;
  server = s;
  await s.start();
}

/** Adds `reg` as `team` by its root's hash; nothing else. */
async function addTeam(reg: Built, id = "team"): Promise<void> {
  const r = await run(["registry", "add", id, "--dir", reg.dir, "--root-sha256", reg.rootSha256]);
  expect(r.err, "registry add").toBe("");
  expect(r.code).toBe(0);
}

async function plugins(): Promise<Array<{ id: string; version: string; enabled: boolean; autoUpdate: boolean }>> {
  const r = await run(["plugin", "ls", "--json"], NOT_A_TERMINAL);
  return (JSON.parse(r.out) as { plugins: Array<{ id: string; version: string; enabled: boolean; autoUpdate: boolean }> }).plugins;
}

/** The console's audit rows of `kind` (the bundled pack's own install is the server's). */
async function audited(kind: string): Promise<Array<{ outcome: string; details: Record<string, unknown> }>> {
  const r = await run(["audit", "--kind", kind, "--json"], NOT_A_TERMINAL);
  return (JSON.parse(r.out) as { entries: Array<{ principalKind: string; outcome: string; details: Record<string, unknown> }> }).entries.filter((e) => e.principalKind === "console");
}

describe("the terminal gate", () => {
  const MUTATING = [
    ["registry", "add", "team", "--dir", "/nowhere", "--root-sha256", "a".repeat(64)],
    ["registry", "rm", "team"],
    ["registry", "forget", "--root", "a".repeat(64)],
    ["plugin", "install", ID],
    ["plugin", "update", ID],
    ["plugin", "rm", ID],
    ["plugin", "enable", ID],
    ["plugin", "disable", ID],
    ["plugin", "agents", ID, "allow"],
  ];

  // Every mutating command's gate is the one `requireTty` check, which the in-process runs reach
  // for each command; the process path (the real terminal test, `main.ts`'s dispatch, exit code
  // and stderr line, and a read that exits on its own) is the same for all of them, so two
  // children carry it (#411: fourteen children in series, about 1 s each idle and over 10 s on a
  // loaded host, outran the timeout).
  test("non_tty_mutations_are_console_needs_tty_and_reads_run_anywhere", { timeout: 90_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0"] });
    await addTeam(reg);
    const [mutation, read] = await Promise.all([spawned(["plugin", "install", ID]), spawned(["registry", "status", "team"])]);
    expect(mutation.code).toBe(7);
    expect(mutation.err).toMatch(/^finisherd: CONSOLE_NEEDS_TTY: /);
    expect(read.code, read.err).toBe(0);
    for (const argv of MUTATING) {
      // Exit 7 alone would also be a confirmation refused after connecting: the gate's own error.
      const r = await run(argv, NOT_A_TERMINAL);
      expect(r.code, argv.join(" ")).toBe(7);
      expect(r.err, argv.join(" ")).toMatch(/CONSOLE_NEEDS_TTY/);
      expect(r.err, argv.join(" ")).not.toMatch(/CONFIRMATION_REQUIRED/);
    }
    expect(await plugins()).toEqual(expect.not.arrayContaining([expect.objectContaining({ id: "@acme/pack" })]));
    // Reading needs no terminal and no code: a prompt that refuses any use.
    const untouchable: Prompt = {
      isInteractive: () => false,
      show: () => {
        throw new Error("a read showed something to confirm");
      },
      ask: async () => {
        throw new Error("a read asked something");
      },
    };
    for (const argv of [["registry", "ls"], ["registry", "status", "team"], ["registry", "refresh"], ["plugin", "search", "acme"], ["plugin", "info", "@acme/pack"], ["plugin", "ls"]]) {
      const r = await run(argv, untouchable);
      expect(r.code, `${argv.join(" ")}: ${r.err}`).toBe(0);
      expect(r.err, argv.join(" ")).toBe("");
    }
    const found = await run(["plugin", "search", "acme"], NOT_A_TERMINAL);
    expect(found.out).toContain("@acme/pack 1.0.0");
  });
});

describe("plugin search", () => {
  // #428: a listing this host would refuse carries `incompatible` ({wanted, host, missing?}, the
  // `PLUGIN_HOST_API` details); the console prints a second, indented line; `--json` passes it on.
  test("listing_lines_mark_what_this_host_would_refuse", () => {
    const base: Listing = { registryId: "team", id: "@acme/pack", latest: "1.0.0", versions: ["1.0.0"], kind: "content", license: "MIT" };
    expect(listingLines(base)).toEqual(["@acme/pack 1.0.0  content  MIT  registry team"]);
    expect(listingLines({ ...base, incompatible: { wanted: "^2.0", host: "1.6.0" } })).toEqual([
      "@acme/pack 1.0.0  content  MIT  registry team",
      "  not installable here: needs host API ^2.0 (this host 1.6.0)",
    ]);
    const lines = listingLines({ ...base, incompatible: { wanted: "^1.0", host: "1.6.0", missing: ["call:media.frames", "call:x\u001b[2J"] } });
    expect(lines[1]).toBe("  not installable here: requires call:media.frames, call:x\\u{1b}[2J, which this host lacks (host API ^1.0, this host 1.6.0)");
  });

  // #481: a platform the plan refuses (`platformExcluded`, the `PLUGIN_PLATFORM` details): its
  // own line, after the host API's when both apply.
  test("listing_lines_mark_a_platform_this_host_is_not", () => {
    const base: Listing = { registryId: "team", id: "@acme/tool", latest: "1.0.0", versions: ["1.0.0"], kind: "code", license: "MIT" };
    expect(listingLines({ ...base, platformExcluded: { platforms: ["darwin-arm64", "linux-x64"], platform: "win32-x64" } })).toEqual([
      "@acme/tool 1.0.0  code  MIT  registry team",
      "  not installable here: runs on darwin-arm64, linux-x64 (this host win32-x64)",
    ]);
    const both = listingLines({ ...base, incompatible: { wanted: "^2.0", host: "1.6.0" }, platformExcluded: { platforms: ["darwin-arm64"], platform: "linux-x64" } });
    expect(both.slice(1)).toEqual(["  not installable here: needs host API ^2.0 (this host 1.6.0)", "  not installable here: runs on darwin-arm64 (this host linux-x64)"]);
    // Hostile spellings go through `safe()`.
    const odd = listingLines({ ...base, platformExcluded: { platforms: ["x\u001b[2J" as never], platform: "y\u001b[2J" as never } });
    expect(odd[1]).toBe("  not installable here: runs on x\\u{1b}[2J (this host y\\u{1b}[2J)");
  });

  // #535: a Node range the plan refuses (`nodeExcluded`, the `PLUGIN_NODE_VERSION` details): its
  // own line, after the platform's when both apply.
  test("listing_lines_mark_a_node_range_this_host_misses", () => {
    const base: Listing = { registryId: "team", id: "@acme/glue", latest: "1.0.0", versions: ["1.0.0"], kind: "code", license: "MIT" };
    expect(listingLines({ ...base, nodeExcluded: { wanted: ">=99.0", node: "24.22.2" } })).toEqual([
      "@acme/glue 1.0.0  code  MIT  registry team",
      "  not installable here: needs Node >=99.0 (this host 24.22.2)",
    ]);
    const all = listingLines({
      ...base,
      incompatible: { wanted: "^2.0", host: "1.6.0" },
      platformExcluded: { platforms: ["darwin-arm64"], platform: "linux-x64" },
      nodeExcluded: { wanted: ">=99.0", node: "24.22.2" },
    });
    expect(all.slice(1)).toEqual([
      "  not installable here: needs host API ^2.0 (this host 1.6.0)",
      "  not installable here: runs on darwin-arm64 (this host linux-x64)",
      "  not installable here: needs Node >=99.0 (this host 24.22.2)",
    ]);
    // Hostile spellings go through `safe()`.
    const odd = listingLines({ ...base, nodeExcluded: { wanted: "x\u001b[2J", node: "y\u001b[2J" } });
    expect(odd[1]).toBe("  not installable here: needs Node x\\u{1b}[2J (this host y\\u{1b}[2J)");
  });

  // #652: signed metadata this host does not understand (`needsNewerHost`, the
  // `PLUGIN_HOST_TOO_OLD` keys): marked in search and `info`, never hidden.
  test("search_and_info_mark_a_version_that_needs_a_newer_finisher", () => {
    const base: Listing = { registryId: "team", id: "@acme/glue", latest: "2.0.0", versions: ["2.0.0"], kind: "theme", license: "MIT" };
    expect(listingLines({ ...base, needsNewerHost: { keys: ["embargo", "kind\u001b[2J"] } })).toEqual([
      "@acme/glue 2.0.0  theme  MIT  registry team",
      "  not installable here: needs a newer Finisher (does not understand embargo, kind\\u{1b}[2J)",
    ]);
    const v: VersionInfo = { version: "2.0.0", yanked: false, kind: "code", hostApi: "^1.0", platforms: [], license: "MIT", permissionsDigest: "d", manifestSha256: "s", bytesUnpacked: 10, target: "acme/glue/2.0.0.finpkg", length: 10, sha256: "s" };
    const lines = infoLines("@acme/glue", undefined, [{ registryId: "team", id: "@acme/glue", versions: [v, { ...v, needsNewerHost: { keys: ["embargo"] } }], advisories: [] }]);
    expect(lines[3]).not.toContain("newer Finisher");
    expect(lines[4]).toMatch(/^ {4}2\.0\.0 {2}code .*  needs a newer Finisher \(does not understand embargo\)$/);
  });

  /** This host's plugin platform, and one it is not. */
  const here = `${process.platform}-${process.arch}`;
  const elsewhere = here === "darwin-arm64" ? "win32-x64" : "darwin-arm64";

  test("search_marks_and_json_passes_incompatible_through", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({
      packages: [
        "@acme/pack@1.0.0",
        // `media.frames` is unserved (8D's); `media.pcm` is served since 8C Task 16, so requiring it is fine.
        { id: "@acme/needs", version: "1.0.0", signed: { requires: ["call:media.frames", "kind:captionStyles"] } },
        { id: "@acme/served", version: "1.0.0", signed: { requires: ["call:media.pcm", "kind:captionStyles"] } },
        { id: "@acme/later", version: "1.0.0", signed: { hostApi: "^2.0" } },
        // #481: a code plugin for a platform other than this host's, whatever host runs this.
        { id: "@acme/elsewhere", version: "1.0.0", signed: { kind: "code", platforms: [elsewhere] } },
        // #535: a node plugin whose range no Node this test runs on satisfies.
        { id: "@acme/glue", version: "1.0.0", signed: { kind: "code", node: ">=999.0" } },
      ],
    });
    await addTeam(reg);
    const r = await run(["plugin", "search", "acme", "--json"], NOT_A_TERMINAL);
    expect(r.code, r.err).toBe(0);
    const hits = JSON.parse(r.out) as Array<{ id: string; incompatible?: { wanted: string; host: string; missing?: string[] } }>;
    const by = (id: string) => hits.find((h) => h.id === id);
    const host = expect.stringMatching(/^\d+\.\d+\.\d+$/);
    expect(by("@acme/pack")?.incompatible).toBeUndefined();
    expect(by("@acme/needs")?.incompatible).toEqual({ wanted: "^1.0", host, missing: ["call:media.frames"] });
    expect(by("@acme/served")).toBeDefined();
    expect(by("@acme/served")?.incompatible).toBeUndefined();
    expect(by("@acme/later")?.incompatible).toEqual({ wanted: "^2.0", host });
    const plain = await run(["plugin", "search", "acme"], NOT_A_TERMINAL);
    expect(plain.out).toMatch(/@acme\/later 1\.0\.0 .*\n  not installable here: needs host API \^2\.0 \(this host \d+\.\d+\.\d+\)\n/);
    expect(plain.out).toContain("  not installable here: requires call:media.frames, which this host lacks (host API ^1.0, this host ");
    const marked = (hits as Array<{ id: string; platformExcluded?: { platforms: string[]; platform: string } }>).find((h) => h.id === "@acme/elsewhere");
    expect(marked?.platformExcluded).toEqual({ platforms: [elsewhere], platform: here });
    expect(by("@acme/pack")).not.toHaveProperty("platformExcluded");
    expect(plain.out).toContain(`  not installable here: runs on ${elsewhere} (this host ${here})`);
    // The server's own Node, as the plan's `PLUGIN_NODE_VERSION` names it.
    const node = process.versions.node;
    const glue = (hits as Array<{ id: string; nodeExcluded?: { wanted: string; node: string } }>).find((h) => h.id === "@acme/glue");
    expect(glue?.nodeExcluded).toEqual({ wanted: ">=999.0", node });
    expect(by("@acme/elsewhere")).not.toHaveProperty("nodeExcluded");
    expect(plain.out).toContain(`  not installable here: needs Node >=999.0 (this host ${node})`);
  });
});

describe("registry add", () => {
  test("console_add_without_root_requires_typed_hash", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0"] });
    // Nothing typed, then something else typed: no registry is added, nothing is trusted. The
    // hash is asked for before it is shown (review L1): nothing of the folder's root appears
    // on a screen that is not matched, neither its hash nor its key ids.
    for (const typed of ["", "0".repeat(64), "not a hash"]) {
      const p = person(typed);
      const r = await run(["registry", "add", "team", "--dir", reg.dir], p);
      expect(r.code, typed).toBe(7);
      expect(r.err).toContain("CONFIRMATION_REQUIRED");
      expect(p.shown.join("\n")).not.toContain(reg.rootSha256);
      expect(p.shown.join("\n")).not.toMatch(/root keys|[0-9a-f]{64}/);
      expect(r.err + r.out).not.toContain(reg.rootSha256);
      expect(p.asked, typed).toEqual(["Root SHA-256: "]);
    }
    expect((await run(["registry", "ls", "--json"], NOT_A_TERMINAL)).out).toContain('"registries":[]');
    expect(await audited("registry.trust")).toEqual([]);
    // The hash typed back (upper case too) and a y add it, and list its plugins.
    const p = person(reg.rootSha256.toUpperCase(), "y");
    const r = await run(["registry", "add", "team", "--dir", reg.dir], p);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    expect(p.asked).toEqual(["Root SHA-256: ", "Proceed? [y/N] "]);
    // Only now, matched, the root is described.
    expect(p.shown.join("\n")).toContain("That matches this folder's first root:");
    expect(p.shown.join("\n")).toMatch(/root keys: [0-9a-f]{64}.*\(1 must sign\)/);
    expect(r.out).toContain(`Added registry team (root ${reg.rootSha256})`);
    expect(r.out).toContain("It lists 1 plugins");
    expect((await run(["registry", "ls"], NOT_A_TERMINAL)).out).toContain(`root ${reg.rootSha256}`);
    expect(await audited("registry.trust")).toMatchObject([{ outcome: "ok", details: { registryId: "team", rootSha256: reg.rootSha256 } }]);
  });

  test("a_wrong_root_flag_adds_nothing_and_a_root_file_works", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0"] });
    const bad = await run(["registry", "add", "team", "--dir", reg.dir, "--root-sha256", "0".repeat(64)]);
    expect(bad.code).toBe(7);
    expect(bad.err).toContain("REGISTRY_UNTRUSTED");
    // A root file inside the registry's folder is warned about (review L1), and works.
    const inside = person();
    expect((await run(["registry", "add", "team", "--dir", reg.dir, "--root", join(reg.dir, "metadata", "1.root.json")], inside)).code).toBe(0);
    expect(inside.shown.join("\n")).toContain("is inside the registry's folder");
    expect((await run(["registry", "add", "team", "--dir", reg.dir, "--root-sha256", reg.rootSha256])).err).toContain("REGISTRY_EXISTS");
    // Usage mistakes are caught before anything connects.
    expect((await run(["registry", "add", "team"])).code).toBe(2);
    expect((await run(["registry", "add", "team", "--dir", reg.dir, "--root", "x", "--root-sha256", reg.rootSha256])).code).toBe(2);
    expect((await run(["registry", "add", "Team", "--dir", reg.dir])).code).toBe(2);
  });

  test("a_root_file_outside_the_folder_is_not_warned_about", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0"] });
    const outside = join(tmp, "publisher-root.json");
    copyFileSync(join(reg.dir, "metadata", "1.root.json"), outside);
    const p = person();
    expect((await run(["registry", "add", "team", "--dir", reg.dir, "--root", outside], p)).code).toBe(0);
    expect(p.shown.join("\n")).not.toContain("inside the registry's folder");
  });

  test("registry_rm_and_forget_keep_and_drop_trust", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0"] });
    await addTeam(reg);
    expect((await run(["registry", "rm", "team"], person("y"))).code).toBe(7);
    const removing = person();
    const gone = await run(["registry", "rm", "team"], removing);
    expect(gone.code).toBe(0);
    expect(removing.asked).toEqual(["Type the registry's id to confirm: "]);
    expect((await run(["registry", "status", "team"], NOT_A_TERMINAL)).code).toBe(3);
    // Adding it again resumes; forgetting its root drops what was trusted.
    await addTeam(reg);
    await run(["registry", "rm", "team"]);
    // Both take the target typed back: the registry's id, the root's first 8 characters.
    expect((await run(["registry", "forget", "--root", reg.rootSha256], person("y"))).code).toBe(7);
    const p = person();
    expect((await run(["registry", "forget", "--root", reg.rootSha256], p)).code).toBe(0);
    expect(p.shown.join("\n")).toContain(reg.rootSha256);
    expect(p.shown).toContain(`To confirm, type the root's first 8 characters: ${reg.rootSha256.slice(0, 8)}`);
    expect((await audited("registry.forget")).map((e) => e.details.rootSha256)).toEqual([reg.rootSha256]);
  });
});

describe("plugin install", () => {
  test("console_install_prints_plan_and_needs_yes", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: ["@acme/pack@1.0.0"] }));
    // Anything but y cancels, after the plan and before anything is sent.
    const no = person("no");
    const refused = await run(["plugin", "install", "@acme/pack"], no);
    expect(refused.code).toBe(7);
    expect(refused.err).toContain("CONFIRMATION_REQUIRED");
    expect(no.asked).toEqual(["Proceed? [y/N] "]);
    expect(no.shown.join("\n")).toContain("This installs @acme/pack 1.0.0, exactly as the plan above.");
    expect(await plugins()).toEqual(expect.not.arrayContaining([expect.objectContaining({ id: "@acme/pack" })]));
    // yes (or y): installed, with no code shown or asked for.
    const yes = person("yes");
    const r = await run(["plugin", "install", "@acme/pack"], yes);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    const shown = yes.shown.join("\n");
    expect(shown).toContain("Install @acme/pack 1.0.0 from registry team");
    expect(shown).toContain("a content pack");
    expect(shown).toMatch(/Licence: \S+ \(permissive\)/);
    expect(shown).toContain("Risk: low");
    expect(shown).toContain("Permissions: none");
    expect(shown).not.toContain("THIRD-PARTY CODE");
    expect(yes.asked).toEqual(["Proceed? [y/N] "]);
    expect(r.out).toContain("Installed @acme/pack 1.0.0 (enabled)");
    expect(await plugins()).toContainEqual(expect.objectContaining({ id: "@acme/pack", version: "1.0.0", enabled: true, autoUpdate: false }));
    expect(await audited("plugin.install")).toMatchObject([{ outcome: "ok", details: { pluginId: "@acme/pack", version: "1.0.0", registryId: "team" } }]);
    // Again: it is installed already; the plan says so and nothing is asked.
    const again = await run(["plugin", "install", "@acme/pack"], person("yes"));
    expect(again.code).not.toBe(0);
    expect(again.err).toContain("PLUGIN_ALREADY_INSTALLED");
  });

  /** Review M3: a plan made and not installed gave up its slot (a principal has 4 open at most). */
  test("every_exit_after_a_plan_discards_it", { timeout: 90_000 }, async () => {
    await start();
    await addTeam(registry({ packages: ["@acme/pack@1.0.0", { id: "@acme/gpl", version: "1.0.0", license: "MPL-2.0" }, code("1.0.0", [{ perm: "project:read" }])] }));
    // Eight abandoned plans: cancelled with `no`, refused for want of --accept-copyleft, and the
    // third-party code's id typed wrong. Without the discard the fifth would be TOO_MANY_PLANS.
    for (let i = 0; i < 3; i++) expect((await run(["plugin", "install", "@acme/pack"], person("no"))).err).toContain("CONFIRMATION_REQUIRED");
    for (let i = 0; i < 3; i++) expect((await run(["plugin", "install", "@acme/gpl"], person("yes"))).err).toContain("--accept-copyleft");
    for (let i = 0; i < 2; i++) expect((await run(["plugin", "install", ID], person("wrong"))).err).toContain("CONFIRMATION_REQUIRED");
    const r = await run(["plugin", "install", "@acme/pack"], person("yes"));
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    expect(await plugins()).toContainEqual(expect.objectContaining({ id: "@acme/pack", enabled: true }));
  });

  test("auto_update_flag_is_sent_and_shown", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: ["@acme/pack@1.0.0"] }));
    const r = await run(["plugin", "install", "@acme/pack", "--auto-update"], person("yes"));
    expect(r.code).toBe(0);
    expect(r.out).toContain("updates itself");
    expect(await plugins()).toContainEqual(expect.objectContaining({ id: "@acme/pack", autoUpdate: true }));
  });

  test("console_third_party_code_needs_typed_id", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: [code("1.0.0", [{ perm: "project:read" }, { perm: "gpu" }, NET])] }));
    // `yes` is not enough: the id must be typed back; nothing installs.
    const yes = person("yes");
    const refused = await run(["plugin", "install", ID], yes);
    expect(refused.code).toBe(7);
    expect(refused.err).toContain("CONFIRMATION_REQUIRED");
    expect(yes.asked).toEqual(["Type the plugin's id to confirm: ", "Type the plugin's id to confirm: "]);
    expect(yes.shown).toContain(`To confirm, type the plugin's id: ${ID}`);
    expect(yes.shown.join("\n")).toContain("accepts the risk of its third-party code above");
    expect(await plugins()).toEqual(expect.not.arrayContaining([expect.objectContaining({ id: ID })]));
    // The warning comes before the plan, and each permission has its own line.
    const lines = yes.shown.flatMap((s) => s.split("\n"));
    const warning = lines.findIndex((l) => l.includes("THIRD-PARTY CODE"));
    const perms = lines.map((l, i) => [l, i] as const).filter(([l]) => /^ {2}\[(low|medium|high)\] /.test(l));
    expect(warning).toBe(0);
    expect(perms.map(([l]) => l.replace(/^ {2}\[\w+\] /, ""))).toEqual(["project:read", "gpu", "net (origins: https://api.example.org)"]);
    expect(perms).toHaveLength(3);
    expect(perms.every(([, i]) => i > warning)).toBe(true);
    expect(lines.some((l) => l.trim() === "Risk: high")).toBe(true);
    // The id typed back installs it, switched off, and the log says it was accepted.
    const typed = person(ID);
    const r = await run(["plugin", "install", ID], typed);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    expect(r.out).toContain(`Installed ${ID} 1.0.0 (switched off`);
    expect(await plugins()).toContainEqual(expect.objectContaining({ id: ID, enabled: false }));
    expect(await audited("plugin.install")).toMatchObject([{ outcome: "ok", details: { pluginId: ID, thirdPartyCode: { accepted: true, confined: CONFINED } } }]);
  });

  test("copyleft_needs_its_flag", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: [{ id: "@acme/gpl", version: "1.0.0", license: "MPL-2.0" }] }));
    const p = person("yes");
    const refused = await run(["plugin", "install", "@acme/gpl"], p);
    expect(refused.code).toBe(2);
    expect(refused.err).toContain("--accept-copyleft");
    expect(p.asked).toEqual([]);
    expect((await run(["plugin", "install", "@acme/gpl", "--accept-copyleft"], person("yes"))).code).toBe(0);
  });

  test("ambiguity_asks_for_a_registry", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: ["@acme/pack@1.0.0"] }), "one");
    await addTeam(registry({ packages: ["@acme/pack@2.0.0"] }), "two");
    const p = person("yes");
    const r = await run(["plugin", "install", "@acme/pack"], p);
    expect(r.code).toBe(2);
    expect(r.err).toContain("one, two");
    expect(r.err).toContain("--registry <id>");
    expect(p.asked).toEqual([]);
    const ok = await run(["plugin", "install", "@acme/pack", "--registry", "two"], person("yes"));
    expect(ok.code).toBe(0);
    expect(ok.out).toContain("Installed @acme/pack 2.0.0");
  });
});

describe("plugin update", () => {
  test("console_update_shows_widening", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: [code("1.0.0")] });
    await addTeam(reg);
    expect((await run(["plugin", "install", ID], person(ID))).code).toBe(0);
    publish(reg, { packages: [code("1.1.0", [{ perm: "project:read" }, NET])] });
    expect((await run(["registry", "refresh"], NOT_A_TERMINAL)).code).toBe(0);
    const p = person(ID);
    const r = await run(["plugin", "update", ID], p);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    const shown = p.shown.join("\n");
    expect(shown).toContain(`Update ${ID} 1.0.0 → 1.1.0 from registry team`);
    expect(shown).toContain("Compared with 1.0.0:");
    expect(shown).toContain("+ adds net (origins: https://api.example.org)");
    expect(shown).toContain("The overall risk goes up.");
    expect(r.out).toContain(`Updated ${ID} 1.1.0`);
    expect(await audited("plugin.update")).toMatchObject([{ outcome: "ok", details: { pluginId: ID, version: "1.1.0", permissionsAdded: 1 } }]);
    // Nothing newer: the plan is refused and nothing is asked.
    const none = person(ID);
    expect((await run(["plugin", "update", ID], none)).code).not.toBe(0);
    expect(none.asked).toEqual([]);
  });

  test("downgrade_needs_the_flag_and_the_version_and_two_codes", { timeout: 60_000 }, async () => {
    await start();
    const reg = registry({ packages: ["@acme/pack@1.0.0", "@acme/pack@1.1.0"] });
    await addTeam(reg);
    expect((await run(["plugin", "install", "@acme/pack@1.1.0"], person("yes"))).code).toBe(0);
    // Without the flag the server refuses; the flag without a version is a usage error.
    expect((await run(["plugin", "update", "@acme/pack@1.0.0"], person("yes"))).err).toContain("PLUGIN_DOWNGRADE_REFUSED");
    expect((await run(["plugin", "update", "@acme/pack", "--allow-downgrade"])).code).toBe(2);
    expect((await run(["plugin", "install", "@acme/pack@1.0.0", "--allow-downgrade"])).code).toBe(2);
    const p = person("y", "y");
    const r = await run(["plugin", "update", "@acme/pack@1.0.0", "--allow-downgrade"], p);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    expect(p.shown.join("\n")).toContain("DOWNGRADE @acme/pack 1.1.0 → 1.0.0");
    // The plan and the install are each confirmed.
    expect(p.asked).toEqual(["Proceed? [y/N] ", "Proceed? [y/N] "]);
    expect(r.out).toContain("Downgraded @acme/pack 1.0.0");
  });

  test("root_changed_asks_for_a_registry_and_warns_when_named", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: [code("1.0.0")] }));
    expect((await run(["plugin", "install", ID], person(ID))).code).toBe(0);
    // Another folder under the same registry id: another root.
    expect((await run(["registry", "rm", "team"])).code).toBe(0);
    await addTeam(registry({ packages: [code("1.2.0")] }));
    const p = person(ID);
    const r = await run(["plugin", "update", ID], p);
    expect(r.code).toBe(2);
    expect(r.err).toContain("another root");
    expect(r.err).toContain("--registry <id>");
    expect(p.asked).toEqual([]);
    // Named, the plan carries the warning, first.
    const named = person(ID);
    const done = await run(["plugin", "update", ID, "--registry", "team"], named);
    expect(done.code).toBe(0);
    const lines = named.shown.flatMap((s) => s.split("\n"));
    const changed = lines.findIndex((l) => l.includes("REGISTRY CHANGED"));
    expect(changed).toBeGreaterThanOrEqual(0);
    expect(changed).toBeLessThan(lines.findIndex((l) => l.startsWith("Update ")));
  });
});

describe("plugin rm, enable and disable", () => {
  test("they_change_the_plugin_once_confirmed", { timeout: 60_000 }, async () => {
    await start();
    await addTeam(registry({ packages: ["@acme/pack@1.0.0"] }));
    expect((await run(["plugin", "install", "@acme/pack"], person("yes"))).code).toBe(0);
    const off = await run(["plugin", "disable", "@acme/pack"]);
    expect(off.out).toContain("@acme/pack is now disabled");
    expect(await plugins()).toContainEqual(expect.objectContaining({ id: "@acme/pack", enabled: false }));
    expect((await run(["plugin", "enable", "@acme/pack"])).out).toContain("is now enabled");
    // Deleting its data takes the id typed back; a y is not enough.
    expect((await run(["plugin", "rm", "@acme/pack", "--purge-data"], person("y"))).code).toBe(7);
    const p = person();
    const gone = await run(["plugin", "rm", "@acme/pack", "--purge-data"], p);
    expect(gone.code).toBe(0);
    expect(p.asked).toEqual(["Type the plugin's id to confirm: "]);
    expect(p.shown.join("\n")).toContain("deletes the data it stored");
    expect(await plugins()).toEqual(expect.not.arrayContaining([expect.objectContaining({ id: "@acme/pack" })]));
    // A plugin that is not there is an error; a bad id is a usage error.
    expect((await run(["plugin", "rm", "@acme/pack"])).code).not.toBe(0);
    expect((await run(["plugin", "rm", "not-an-id"])).code).toBe(2);
  });
});

/** The installed row as `plugin info --json` has it. */
async function infoRow(id: string): Promise<{ agentsUnasked?: boolean } | undefined> {
  const r = await run(["plugin", "info", id, "--json"], NOT_A_TERMINAL);
  return (JSON.parse(r.out) as { installed?: { agentsUnasked?: boolean } }).installed;
}

// 8J Task 2 (#873): "agents may call this plugin unasked", the plan's tick, as `--agents allow|ask`
// on install and update (sent only when the plan offers it, as `fin` does), `plugin agents <id>
// allow|ask` afterwards (`plugin.agents.set`), and `plugin info` showing the record.
describe("plugin agents", () => {
  test("install_ticks_with_the_flag_and_asks_without_it", { timeout: 90_000 }, async () => {
    await start();
    await addTeam(registry({ packages: [code("1.0.0", [{ perm: "project:read" }, NET]), code("1.0.0", [{ perm: "project:read" }, NET], "@acme/other"), "@acme/pack@1.0.0"] }));
    // The flag takes allow or ask: anything else is a usage error before anything is planned.
    expect((await run(["plugin", "install", ID, "--agents", "maybe"], person(ID))).code).toBe(2);
    const p = person(ID);
    const r = await run(["plugin", "install", ID, "--agents", "allow"], p);
    expect(r.err).toBe("");
    expect(r.code).toBe(0);
    const shown = p.shown.join("\n");
    expect(shown).toContain("Agents: it can reach the network or use secrets");
    expect(shown).toContain("and lets agents call it without asking you");
    expect((await infoRow(ID))?.agentsUnasked).toBe(true);
    const info = await run(["plugin", "info", ID], NOT_A_TERMINAL);
    expect(info.out).toContain("  agents: may call it without asking you (finisherd plugin agents @acme/tool ask to change)");
    // Without the flag the record is ask, and the plan says how to tick it.
    const q = person("@acme/other");
    expect((await run(["plugin", "install", "@acme/other"], q)).code).toBe(0);
    expect(q.shown.join("\n")).toContain("add --agents allow");
    expect((await infoRow("@acme/other"))?.agentsUnasked).toBe(false);
    expect((await run(["plugin", "info", "@acme/other"], NOT_A_TERMINAL)).out).toContain("  agents: ask you before calling it");
    // A plan that does not offer it: the flag is not sent, and the person is told.
    const c = person("yes");
    const pack = await run(["plugin", "install", "@acme/pack", "--agents", "allow"], c);
    expect(pack.err).toBe("");
    expect(pack.code).toBe(0);
    expect(c.shown.join("\n")).toContain("--agents does not apply: @acme/pack holds neither net nor secrets");
    expect((await infoRow("@acme/pack"))?.agentsUnasked).toBeUndefined();
    expect((await run(["plugin", "info", "@acme/pack"], NOT_A_TERMINAL)).out).not.toContain("agents:");
  });

  test("agents_command_sets_the_record_once_confirmed", { timeout: 90_000 }, async () => {
    await start();
    await addTeam(registry({ packages: [code("1.0.0", [{ perm: "project:read" }, NET]), "@acme/pack@1.0.0"] }));
    expect((await run(["plugin", "install", ID], person(ID))).code).toBe(0);
    expect((await run(["plugin", "install", "@acme/pack"], person("yes"))).code).toBe(0);
    // Anything but y changes nothing.
    const no = person("no");
    expect((await run(["plugin", "agents", ID, "allow"], no)).err).toContain("CONFIRMATION_REQUIRED");
    expect(no.shown.join("\n")).toContain(`This lets agents call ${ID} without asking you.`);
    expect((await infoRow(ID))?.agentsUnasked).toBe(false);
    const yes = await run(["plugin", "agents", ID, "allow"]);
    expect(yes.err).toBe("");
    expect(yes.out).toContain(`Agents may now call ${ID} without asking you.`);
    expect((await infoRow(ID))?.agentsUnasked).toBe(true);
    const back = await run(["plugin", "agents", ID, "ask"]);
    expect(back.out).toContain(`Agents now ask you before calling ${ID}.`);
    expect((await infoRow(ID))?.agentsUnasked).toBe(false);
    // Newest first.
    expect(await audited("plugin.agents")).toMatchObject([
      { outcome: "ok", details: { pluginId: ID, unasked: false } },
      { outcome: "ok", details: { pluginId: ID, unasked: true } },
    ]);
    // Usage: allow or ask, one id; a plugin holding neither net nor secrets is refused by the server.
    for (const argv of [["plugin", "agents", ID], ["plugin", "agents", ID, "maybe"], ["plugin", "agents", "not-an-id", "ask"], ["plugin", "agents", ID, "ask", "more"]]) {
      expect((await run(argv)).code, argv.join(" ")).toBe(2);
    }
    const pack = await run(["plugin", "agents", "@acme/pack", "allow"]);
    expect(pack.code).not.toBe(0);
    expect(pack.err).toContain("INVALID_REQUEST");
  });

  test("an_update_that_widens_resets_the_tick_unless_given_again", { timeout: 90_000 }, async () => {
    await start();
    const reg = registry({ packages: [code("1.0.0", [{ perm: "project:read" }, NET])] });
    await addTeam(reg);
    expect((await run(["plugin", "install", ID, "--agents", "allow"], person(ID))).code).toBe(0);
    // An update asking for nothing more keeps it, and says so.
    publish(reg, { packages: [code("1.1.0", [{ perm: "project:read" }, NET])] });
    expect((await run(["registry", "refresh"], NOT_A_TERMINAL)).code).toBe(0);
    const kept = person(ID);
    expect((await run(["plugin", "update", ID], kept)).code).toBe(0);
    expect(kept.shown.join("\n")).toContain("Agents may call it without asking you now; this update keeps that (--agents ask to change).");
    expect(kept.shown.join("\n")).toContain("and agents keep calling it without asking you.");
    expect((await infoRow(ID))?.agentsUnasked).toBe(true);
    // Another origin: the record goes back to ask, and the plan says so.
    publish(reg, { packages: [code("1.2.0", [{ perm: "project:read" }, { perm: "net", origins: ["https://api.example.org", "https://b.example.org"] }])] });
    expect((await run(["registry", "refresh"], NOT_A_TERMINAL)).code).toBe(0);
    const reset = person(ID);
    expect((await run(["plugin", "update", ID], reset)).code).toBe(0);
    expect(reset.shown.join("\n")).toContain("This update widens what it can reach, so agents ask you again unless you add --agents allow.");
    expect((await infoRow(ID))?.agentsUnasked).toBe(false);
    // Ticked again with the flag on a widening update.
    publish(reg, { packages: [code("1.3.0", [{ perm: "project:read" }, { perm: "net", origins: ["https://api.example.org", "https://b.example.org", "https://c.example.org"] }])] });
    expect((await run(["registry", "refresh"], NOT_A_TERMINAL)).code).toBe(0);
    expect((await run(["plugin", "update", ID, "--agents", "allow"], person(ID))).code).toBe(0);
    expect((await infoRow(ID))?.agentsUnasked).toBe(true);
  });
});
