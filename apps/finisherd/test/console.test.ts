// The `finisherd` console (plan 5A Task 8): dispatch, the console's own handshake, the TTY gate,
// confirmations (`y`, or a name typed back), read-only and service commands, the graceful stop, and that nothing
// secret is printed. Commands run in-process through an injected `Prompt`, and spawned with
// piped stdio for the cases a terminal decides.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { answerChallenge, issueChallenge } from "../src/auth/challenges.ts";
import { authDir } from "../src/auth/keys.ts";
import { connectConsole } from "../src/console/client.ts";
import { CONFIRM_TRIES } from "../src/console/confirm.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { printFailure } from "../src/console/format.ts";
import { isServeCommand, runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer } from "./support/agent-server.ts";
import { TEST_TIMEOUT_MS } from "./support/hang-guard.ts";
import { person } from "./support/person.ts";
import type { Connection } from "../src/connections.ts";
import { connectProved, type Exit, ok, type RunningServer, startServer } from "./support/ndjson-client.ts";

const MAIN = fileURLToPath(new URL("../src/main.ts", import.meta.url));

let tmp: string;
let serverData: string;
let server: RunningServer | AgentServer | undefined;

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = mkdtempSync(join(tmpdir(), "finisherd-console-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true });
});

function env(): NodeJS.ProcessEnv {
  const { DO_NOT_TRACK: _d, FIN_DIAGNOSTICS: _f, FIN_TRAINING: _t, FIN_SERVER_DATA: _s, ...rest } = process.env;
  return rest;
}

/**
 * A fresh server in this process (its own server data, socket, `finisherd.json` and console
 * key): what these tests check is the console against a server, not the server's process. A
 * spawned one costs ~1 CPU-s to load the server graph per test; the tests that prove the process
 * (`serve` from the command line, the graceful stop's exit) spawn it (`spawnedServer`). On
 * Windows it is spawned too: a server there takes native state the process keeps after its stop
 * (the ACL broker's handles, the token's and threads' DACLs), which belongs to a child.
 */
async function start(): Promise<Pick<AgentServer, "info" | "serverData">> {
  if (process.platform === "win32") return spawnedServer();
  const s = new AgentServer(serverData);
  s.quietStdout = true;
  server = s;
  await s.start();
  return s;
}

/** `node src/main.ts` as a process, for the tests that prove the process itself. */
async function spawnedServer(): Promise<RunningServer> {
  const s = await startServer(serverData, 15_000, env());
  server = s;
  return s;
}

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };

/** Runs a console command in-process; resolves with its exit code and what it printed. */
async function run(argv: string[], prompt: Prompt = person()): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const code = await runConsole([...argv, "--server-data", serverData], {
    prompt,
    output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) },
  });
  return { code, out, err };
}

/** Spawns `finisherd <argv>` with piped stdio (not a terminal). */
function spawned(argv: string[]): Promise<{ code: number | null; out: string; err: string }> {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [MAIN, ...argv, "--server-data", serverData], { stdio: ["pipe", "pipe", "pipe"], env: env() });
    let out = "";
    let err = "";
    child.stdout.setEncoding("utf8").on("data", (d: string) => (out += d));
    child.stderr.setEncoding("utf8").on("data", (d: string) => (err += d));
    // What `yes |` would send.
    child.stdin.end("y\ny\ny\n");
    // `close`, not `exit`: stdout can still arrive after the process exits.
    child.once("close", (code) => resolve({ code, out, err }));
  });
}

/**
 * Spawns every `argv` with at most `limit` in flight and resolves in order. A spawned `finisherd`
 * costs ~1 CPU-s to load; run one after another, a loaded machine (load average 30) spends the
 * test's whole budget on process start-up, not on anything the test checks.
 */
async function spawnedAll(argvs: ReadonlyArray<string[]>, limit = 6): Promise<Array<{ code: number | null; out: string; err: string }>> {
  const results = new Array<{ code: number | null; out: string; err: string }>(argvs.length);
  let next = 0;
  const lane = async () => {
    for (let i = next++; i < argvs.length; i = next++) results[i] = await spawned(argvs[i]!);
  };
  await Promise.all(Array.from({ length: Math.min(limit, argvs.length) }, lane));
  return results;
}

const settings = () => (existsSync(join(serverData, "settings.json")) ? readFileSync(join(serverData, "settings.json"), "utf8") : undefined);
const codeOf = (e: Exit) => (e.ok ? undefined : e.error.code);

describe("dispatch and connection", () => {
  test("serve_is_default_and_flags_still_serve", async () => {
    expect([[], ["serve"], ["--server-data", "x"], ["serve", "--server-data", "x"]].map(isServeCommand)).toEqual([true, true, true, true]);
    expect([["status"], ["stop"], ["audit"], ["diagnostics"], ["project"], ["agent"], ["--help"]].map(isServeCommand)).toEqual(Array(7).fill(false));
    // `finisherd serve --server-data <dir>` serves; `startServer` uses the flags-only form.
    const child = spawn(process.execPath, [MAIN, "serve", "--server-data", serverData], { stdio: "ignore", env: env() });
    const exited = new Promise<number | null>((r) => child.once("exit", r));
    // Loading the server takes seconds on a loaded machine: poll to a deadline, and stop at once if it died.
    let died: number | null | undefined;
    void exited.then((c) => (died = c));
    for (const end = Date.now() + 25_000; died === undefined && Date.now() < end && !existsSync(join(serverData, "finisherd.json")); ) await new Promise((r) => setTimeout(r, 25));
    expect(died, "the server exited before it was ready").toBeUndefined();
    expect(existsSync(join(serverData, "finisherd.json"))).toBe(true);
    expect((await run(["stop"])).code).toBe(0);
    expect(await exited).toBe(0);
  });

  test("console_proves_as_console", async () => {
    await start();
    const c = await connectConsole(serverData);
    try {
      expect(ok<{ principal: { kind: string; human: boolean } }>(await c.call("auth.whoami", {})).principal).toMatchObject({ kind: "console", human: true });
    } finally {
      await c.close();
    }
  });

  test("console_without_server_is_server_unavailable", async () => {
    const r = await spawned(["status"]);
    expect(r.code).toBe(5);
    expect(r.err).toMatch(/^finisherd: SERVER_UNAVAILABLE: /);
    expect(r.out).toBe("");
  });

  test("unknown commands are usage errors; agent and mcp check their arguments first", async () => {
    for (const [argv, said] of [
      [["nonsense"], "unknown command"],
      [["agent", "mint"], "agent mint needs --label"],
      [["mcp", "setup"], "mcp setup needs --out"],
      [["agent", "mint", "--label", "x", "--scope", "nope"], "unknown scope: nope"],
      [["agent", "revoke"], "agent revoke needs one credential id"],
    ] as const) {
      const r = await run([...argv]);
      expect(r.code, argv.join(" ")).toBe(2);
      expect(r.err).toContain(`finisherd: USAGE: ${said}`);
    }
    expect((await run(["help"])).out).toContain("needs an interactive terminal");
  });

  test("exit codes come from the catalogue (#323)", () => {
    const o = { out: () => {}, err: () => {} };
    const exit = (code: string) => printFailure(o, { code, message: "m" });
    expect(exit("SCOPE_DENIED")).toBe(7);
    expect(exit("APPROVAL_PENDING")).toBe(8);
    expect(exit("MEDIA_BUSY")).toBe(5);
    expect(exit("NO_SUCH_CODE_EVER")).toBe(6);
    for (const code of ["SCOPE_DENIED", "APPROVAL_PENDING", "MEDIA_BUSY", "NO_SUCH_CODE_EVER"]) expect(exit(code), code).toBe(exitCodeOf(code));
  });

  test("8C's model codes exit as the plan says (Task 13)", () => {
    for (const code of ["MODEL_DOWNLOAD_FAILED", "MODEL_MISSING", "MODEL_IN_USE"]) expect(exitCodeOf(code), code).toBe(5);
    expect(exitCodeOf("MODEL_HASH_MISMATCH")).toBe(4);
  });

  test("8C's artifact and analysis codes exit as the plan says (Task 17, read half)", () => {
    for (const code of ["ARTIFACT_NOT_FOUND", "ANALYZER_NOT_FOUND", "ANALYSIS_LANGUAGE_UNSUPPORTED", "WORD_RANGE_INVALID"]) expect(exitCodeOf(code), code).toBe(3);
    for (const code of ["ARTIFACT_STALE", "ANALYSIS_FAILED"]) expect(exitCodeOf(code), code).toBe(4);
  });

  test("codes_reserved: 7G's reserved codes exit 3 (Task 1)", () => {
    for (const code of ["ASSET_UPDATE_INVALID", "GUIDE_TOPIC_UNKNOWN"]) expect(exitCodeOf(code), code).toBe(3);
  });

  test("6B-1's codes exit as the plan says (Task 19)", () => {
    for (const code of ["ENCODER_HUNG", "DECODER_HUNG", "PROXY_UNAVAILABLE", "CACHE_IO"]) expect(exitCodeOf(code), code).toBe(5);
    expect(exitCodeOf("ASSET_CHANGED")).toBe(3);
    // 7C's exit: the job host or the platform could not confine a worker.
    expect(exitCodeOf("SANDBOX_UNAVAILABLE")).toBe(5);
  });

  test("6D's SVG refusals are validation (Task 14)", () => {
    for (const code of ["SVG_UNSAFE", "SVG_INVALID"]) expect(exitCodeOf(code), code).toBe(3);
  });
});

describe("the terminal gate and confirmations", () => {
  const MUTATING = [
    ["audit", "purge", "--all"],
    ["diagnostics", "consent", "diagnostics", "off"],
    ["diagnostics", "off"],
    ["diagnostics", "consent", "training", "off"],
    ["diagnostics", "purge", "--all"],
    ["diagnostics", "project", "default", "01aaaaaaaaaaaaaaaaaaaaaaaa"],
    ["project", "takeover", "01aaaaaaaaaaaaaaaaaaaaaaaa", "--confirm"],
    ["project", "open", "/nowhere/project", "--relocate"],
    ["agent", "mint", "--label", "x"],
    ["agent", "revoke", "01aaaaaaaaaaaaaaaaaaaaaaaa"],
    ["mcp", "setup", "--out", "/nowhere/mcp.json"],
    // 7A Task 12: answering approvals, deleting sessions and the owner's agent settings.
    ["agent", "approve", "01aaaaaaaaaaaaaaaaaaaaaaaa", "allow"],
    ["agent", "delete", "01aaaaaaaaaaaaaaaaaaaaaaaa"],
    ["provider", "key", "set", "openrouter"],
    ["provider", "key", "rm", "01aaaaaaaaaaaaaaaaaaaaaaaa"],
    ["provider", "local", "set", "ollama"],
    ["provider", "local", "rm"],
    ["training", "closed-targets", "cleared"],
    ["library", "add", "/nowhere/library"],
    ["library", "rm", "nothing"],
    ["library", "set", "nothing", "--hydrate", "on"],
    ["folder", "map", "01aaaaaaaaaaaaaaaaaaaaaaaa", "/nowhere/folder"],
  ];

  test("non_tty_is_console_needs_tty", { timeout: 120_000 }, async () => {
    await start();
    const before = settings();
    const results = await spawnedAll(MUTATING);
    for (const [i, argv] of MUTATING.entries()) {
      const r = results[i]!;
      expect(r.code, argv.join(" ")).toBe(7);
      expect(r.err, argv.join(" ")).toMatch(/^finisherd: CONSOLE_NEEDS_TTY: /);
      expect(r.err).not.toMatch(/`|\bfin(isherd)? [a-z]/);
    }
    // In-process, a prompt that is not a terminal is refused the same way.
    expect((await run(["diagnostics", "off"], NOT_A_TERMINAL)).code).toBe(7);
    // Nothing changed: no consent written, nothing purged or confirmed.
    expect(settings()).toBe(before);
    const c = await connectProved(server!, "console");
    const kinds = ok<{ entries: Array<{ kind: string }> }>(await c.call("auth.audit.list", {})).entries.map((e) => e.kind);
    await c.close();
    expect(kinds).not.toContain("consent.change");
    expect(kinds).not.toContain("audit.purge");
    expect(kinds).not.toContain("console.refused");
  });

  test("y_or_the_name_must_be_given", async () => {
    await start();
    const before = settings();
    // y/N: anything but y (or yes) cancels; nothing typed too. One question, nothing changed.
    for (const answer of ["n", "", "sure", "ZZZZZZ"]) {
      const p = person(answer);
      const r = await run(["diagnostics", "off"], p);
      expect(r.code, answer).toBe(7);
      expect(r.err).toContain("CONFIRMATION_REQUIRED");
      expect(p.asked).toEqual(["Proceed? [y/N] "]);
    }
    expect(settings()).toBe(before);
    const yes = person("Y");
    expect((await run(["diagnostics", "off"], yes)).code).toBe(0);
    expect(JSON.parse(settings()!).privacy.diagnostics).toBe("off");
    // Type-the-name: a purge shows the word to type and asks again after a wrong one, then gives up.
    const wrong = person("audit log", "Audit", "yes");
    const r = await run(["audit", "purge", "--all"], wrong);
    expect(r.code).toBe(7);
    expect(r.err).toContain("CONFIRMATION_REQUIRED");
    expect(wrong.asked).toEqual(Array(CONFIRM_TRIES).fill("Type the word to confirm: "));
    expect(wrong.shown).toContain("To confirm, type the word: audit");
    expect(wrong.shown.filter((t) => t.startsWith("That is not audit")).length).toBe(CONFIRM_TRIES - 1);
    // A y is not enough for it, and nothing typed cancels at once.
    expect((await run(["audit", "purge", "--all"], person("y", ""))).code).toBe(7);
    const purges = async () => {
      const c = await connectProved(server!, "console");
      const kinds = ok<{ entries: Array<{ kind: string }> }>(await c.call("auth.audit.list", {})).entries.map((e) => e.kind);
      await c.close();
      return kinds.filter((k) => k === "audit.purge").length;
    };
    expect(await purges()).toBe(0);
    // Wrong once, then right: it goes ahead.
    const second = person("adit", "audit");
    expect((await run(["audit", "purge", "--all"], second)).code).toBe(0);
    expect(second.asked).toHaveLength(2);
    expect(await purges()).toBe(1);
  });

  test("mutation_without_challenge_is_refused", async () => {
    await start();
    const c = await connectConsole(serverData);
    try {
      for (const [tag, payload] of [
        ["auth.audit.purge", { all: true }],
        ["diagnostics.consent", { purpose: "diagnostics", value: "off" }],
        ["diagnostics.purge", { selector: "all" }],
      ] as const) {
        const e = await c.call(tag, payload);
        expect(codeOf(e), tag).toBe("CONFIRMATION_REQUIRED");
        expect(e.ok ? undefined : e.error.details).toMatchObject({ reason: "missing" });
      }
      // Read-only and service calls need none.
      expect(codeOf(await c.call("auth.audit.list", {}))).toBeUndefined();
      expect(codeOf(await c.call("server.status", {}))).toBeUndefined();
    } finally {
      await c.close();
    }
  });

  test("challenge_is_single_use_and_per_connection", async () => {
    await start();
    const [a, b] = [await connectConsole(serverData), await connectConsole(serverData)];
    try {
      const { code } = ok<{ code: string }>(await a.call("console.challenge", {}));
      // Another connection's code is not this one's.
      expect(codeOf(await b.call("auth.audit.purge", { all: true, challenge: code }))).toBe("CONFIRMATION_REQUIRED");
      expect(codeOf(await a.call("auth.audit.purge", { all: true, challenge: code }))).toBeUndefined();
      // Used up.
      const again = await a.call("auth.audit.purge", { all: true, challenge: code });
      expect(again.ok ? undefined : again.error.details).toMatchObject({ reason: "wrong" });
    } finally {
      await Promise.all([a.close(), b.close()]);
    }
  });

  test("challenge_expires_after_60s", () => {
    const c = {} as Connection;
    const t0 = 1_000_000;
    const { code, expiresAt } = issueChallenge(c, t0);
    expect(expiresAt).toBe(t0 + 60_000);
    expect(answerChallenge(c, code, t0 + 60_000)).toBe("expired");
    const fresh = issueChallenge(c, t0).code;
    expect(answerChallenge(c, fresh, t0 + 59_999)).toBeUndefined();
  });

  test("console_training_on_is_consent_ui_only", async () => {
    await start();
    const before = settings();
    const r = await spawned(["diagnostics", "consent", "training", "on"]);
    expect(r.code).toBe(2);
    expect(r.err).toMatch(/^finisherd: CONSENT_UI_ONLY: /);
    expect(r.err).not.toMatch(/`|\bfin(isherd)? [a-z]/);
    // A person at a terminal is refused too, and never asked anything.
    const p = person();
    expect((await run(["diagnostics", "consent", "training", "on"], p)).code).toBe(2);
    expect(p.asked).toEqual([]);
    expect(settings()).toBe(before);
  });
});

describe("read-only, service and confirmed commands", () => {
  test("read_only_commands_run_without_tty", { timeout: 90_000 }, async () => {
    await start();
    const [status, plain, audit, nonsense] = await spawnedAll([["status", "--json"], ["status"], ["audit", "--json", "--limit", "5"], ["audit", "--kind", "nonsense"]]);
    expect(status!.code).toBe(0);
    expect(JSON.parse(status!.out)).toMatchObject({ protocolVersion: 2, envId: server!.info.envId, pid: server!.info.pid, journal: { enabled: expect.any(Boolean) } });
    expect(plain!.out).toContain("Finisher server");
    expect(audit!.code).toBe(0);
    expect(Array.isArray(JSON.parse(audit!.out).entries)).toBe(true);
    expect(nonsense!.code).toBe(2);
  });

  // Two processes start here (the server, then `finisherd stop`), ~1.5 CPU-s each: 2.7 s on a quiet machine, 10 s
  // beside six CPU burners (#1058; the graceful stop itself took under 0.4 s). So the test takes the run's own timeout
  // (`hang-guard.ts`), never vitest's 5 s default when it runs without this repository's config.
  test("stop_shuts_down_gracefully", { timeout: TEST_TIMEOUT_MS }, async () => {
    const s = await spawnedServer();
    // `fin` is not the owner: `server.stop` is human-only for it, and the refused call leaves the server running.
    // Asked of this server: a second server only for this cost the test another start.
    const local = await connectProved(s, "local");
    expect(codeOf(await local.call("server.stop", {}))).toBe("HUMAN_ONLY");
    await local.close();
    expect(s.child.exitCode).toBeNull();
    const exited = new Promise<number | null>((r) => (s.child.exitCode !== null ? r(s.child.exitCode) : s.child.once("exit", r)));
    const r = await spawned(["stop"]);
    expect(r.code, r.err).toBe(0);
    expect(r.out).toContain("stopped");
    expect(await exited, s.stderr()).toBe(0);
    expect(existsSync(join(serverData, "finisherd.json"))).toBe(false);
  });

  test("audit_purge_with_the_word_typed_is_audited", async () => {
    await start();
    const p = person();
    const r = await run(["audit", "purge", "--all"], p);
    expect(r.code).toBe(0);
    expect(p.asked).toEqual(["Type the word to confirm: "]);
    expect(r.out).toMatch(/^Removed \d+ audit entries\./);
    const list = await run(["audit", "--json"]);
    const entries = JSON.parse(list.out).entries as Array<{ kind: string; principalKind: string; details: Record<string, unknown> }>;
    expect(entries[0]).toMatchObject({ kind: "audit.purge", principalKind: "console", details: { reason: "all" } });
  });

  test("takeover_confirm_and_relocate_via_console", { timeout: 30_000 }, async () => {
    await start();
    const dir = join(tmp, "project");
    const local = await connectProved(server!, "local");
    const { projectId } = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" }));
    // `fin` may not do either.
    expect(codeOf(await local.call("project.open", { dir, relocate: true }))).toBe("HUMAN_ONLY");
    expect(codeOf(await local.call("project.takeover", { projectId, confirm: true }))).toBe("HUMAN_ONLY");
    await local.close();
    const relocating = person();
    const opened = await run(["project", "open", dir, "--relocate"], relocating);
    expect(opened.code, opened.err).toBe(0);
    expect(relocating.shown).toContain("To confirm, type the folder's name: project");
    expect(opened.out).toContain(projectId);
    // By id and by folder; the server decides what a takeover of its own project means.
    for (const target of [projectId, dir]) {
      const p = person();
      const r = await run(["project", "takeover", target, "--confirm"], p);
      expect(r.err, target).not.toMatch(/HUMAN_ONLY|CONFIRMATION_REQUIRED|CONSOLE_NEEDS_TTY/);
      expect(p.asked).toEqual(["Type the project id's first 8 characters to confirm: "]);
      expect(p.shown).toContain(`To confirm, type the project id's first 8 characters: ${projectId.slice(0, 8)}`);
      if (r.code === 0) expect(JSON.parse(r.out)).toBeTypeOf("object");
      else expect(r.err).toMatch(/LEASE_TAKEOVER_REFUSED/);
    }
    // A y is not the id: nothing is taken over. Without the flag it is a usage error, before anything is asked.
    expect((await run(["project", "takeover", projectId, "--confirm"], person("y", "", ""))).err).toContain("CONFIRMATION_REQUIRED");
    expect((await run(["project", "takeover", projectId])).code).toBe(2);
    // `--branch` names the lease taken over (U2 stage 3 Task 12; default `main`), resolved to its
    // id before anything is asked, and named with it in the confirmation.
    const onMain = person();
    const taken = await run(["project", "takeover", projectId, "--branch", "MAIN", "--confirm"], onMain);
    expect(taken.code, taken.err).toBe(0);
    expect(JSON.parse(taken.out).leases.main.state).toBe("held");
    expect(onMain.shown.some((l: string) => l.includes("branch main (main)"))).toBe(true);
    const unknown = person();
    expect((await run(["project", "takeover", projectId, "--branch", "nope", "--confirm"], unknown)).err).toContain("BRANCH_NOT_FOUND");
    expect(unknown.asked).toEqual([]);
    expect((await run(["project", "takeover", projectId, "--branch=", "--confirm"], person())).code).toBe(2);
  });

  test("agent and mcp credentials through the console (Task 9)", { timeout: 30_000 }, async () => {
    await start();
    const out = join(tmp, "agent.json");
    const minted = await run(["agent", "mint", "--label", "night run", "--scope", "server.read", "--scope", "project.read", "--branch", "own", "--idle", "2h", "--out", out]);
    expect(minted.code, minted.err).toBe(0);
    const file = JSON.parse(readFileSync(out, "utf8")) as { v: number; kind: string; id: string; key: string; env: string };
    expect(file).toMatchObject({ v: 1, kind: "agent", env: server!.info.envId });
    if (process.platform !== "win32") expect(statSync(out).mode & 0o777).toBe(0o600);
    expect(minted.out).toContain(file.id);
    expect(minted.out).not.toContain(file.key);
    // An existing file is refused before anything is minted; a no mints nothing and leaves no file.
    expect((await run(["agent", "mint", "--label", "again", "--out", out])).code).toBe(2);
    const other = join(tmp, "other.json");
    expect((await run(["agent", "mint", "--label", "wrong", "--out", other], person("n"))).code).toBe(7);
    expect(existsSync(other)).toBe(false);
    // Listing needs no terminal.
    const listed = await run(["agent", "credentials", "--json"], NOT_A_TERMINAL);
    expect(listed.code, listed.err).toBe(0);
    const creds = (JSON.parse(listed.out) as { credentials: Array<Record<string, unknown>> }).credentials;
    expect(creds).toHaveLength(1);
    expect(creds[0]).toMatchObject({ id: file.id, label: "night run", scopes: ["server.read", "project.read"], branches: ["own"], idleExpiryS: 7200, status: "live" });
    expect(listed.out).not.toContain(file.key);
    expect((await run(["agent", "credentials"], NOT_A_TERMINAL)).out).toContain(file.id);
    // `mcp setup` writes an mcp credential; without --out `agent mint` shows the file once.
    const mcpOut = join(tmp, "mcp.json");
    expect((await run(["mcp", "setup", "--out", mcpOut])).code).toBe(0);
    expect(JSON.parse(readFileSync(mcpOut, "utf8"))).toMatchObject({ v: 1, kind: "mcp" });
    const shown = await run(["agent", "mint", "--label", "shown"]);
    expect(shown.code, shown.err).toBe(0);
    expect(shown.out).toMatch(/"v":1,"kind":"agent"/);
    // Revoking asks y/N; the credential is gone from the live list, kept in --all.
    const p = person();
    const revoked = await run(["agent", "revoke", file.id], p);
    expect(revoked.code, revoked.err).toBe(0);
    expect(revoked.out).toContain(`Revoked credential ${file.id}`);
    expect(p.asked).toEqual(["Proceed? [y/N] "]);
    expect((await run(["agent", "credentials"], NOT_A_TERMINAL)).out).not.toContain(file.id);
    expect((await run(["agent", "credentials", "--all"], NOT_A_TERMINAL)).out).toMatch(new RegExp(`${file.id}  agent  revoked`));
    expect((await run(["agent", "revoke", file.id])).out).toContain("nothing changed");
  });

  test("console_never_prints_secrets", async () => {
    await start();
    const keys = ["local.key", "console.key", "credential.master"]
      .map((f) => join(authDir(serverData), f))
      .filter((f) => existsSync(f))
      .map((f) => readFileSync(f, "utf8").trim());
    expect(keys.length).toBeGreaterThanOrEqual(2);
    const p = person();
    const printed = [
      await run(["status"]),
      await run(["status", "--json"]),
      await run(["diagnostics", "off"], p),
      await run(["audit", "--json"]),
      await run(["audit"]),
      await run(["diagnostics", "consent", "training", "on"]),
    ]
      .map((r) => r.out + r.err)
      .join("\n");
    for (const k of keys) expect(printed).not.toContain(k);
    // The challenge code is never shown: not on the prompt, not in the output or an error.
    expect(p.asked).toEqual(["Proceed? [y/N] "]);
    expect(p.shown.join("\n")).not.toMatch(/\bcode\b|[0-9A-Z]{6}$/m);
    expect(printed).not.toMatch(/serverNonce|clientNonce|"mac"|"proof"|finisher\.ticket\./);
  });
});

describe("diagnostics export --store (Task 10 review L3)", () => {
  test("export_store_reads_the_store_named: the agent-trace store, still content-only here; a bad store is a usage error", async () => {
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ privacy: { diagnostics: "on", training: "on" } }));
    await start();
    // The diagnostics journal holds this run's `session.start`; the trace store holds no agent entry yet.
    const diag = await run(["diagnostics", "export", "--content", "--kind", "session.start"]);
    expect(diag.code, diag.err).toBe(0);
    expect(diag.out.trim().split("\n").length).toBeGreaterThan(0);
    const traces = await run(["diagnostics", "export", "--content", "--store", "agentTraces", "--kind", "session.start"]);
    expect(traces.code, traces.err).toBe(0);
    expect(traces.out).toBe("");
    expect((await run(["diagnostics", "export", "--store", "agentTraces"])).code).toBe(2);
    expect((await run(["diagnostics", "export", "--content", "--store", "nope"])).code).toBe(2);
  });
});

describe("library commands (plan 5D Task 14)", () => {
  type Listed = { libraries: Array<{ id: string; name: string; state: string; hydrate: boolean; bandwidthMiBs?: number; aliases: string[] }> };
  const library = async (): Promise<Listed["libraries"]> => {
    const c = await connectProved(server!, "console");
    try {
      return ok<Listed>(await c.call("library.list", {})).libraries;
    } finally {
      await c.close();
    }
  };
  /** Until the library's first scan has ended. */
  const scanned = async (id: string): Promise<void> => {
    const c = await connectProved(server!, "console");
    try {
      for (let i = 0; i < 1500; i++) {
        const { libraryView: l } = ok<{ libraryView: { lastScan?: { outcome: string } } }>(await c.call("library.status", { id }));
        if (l.lastScan !== undefined) return void expect(l.lastScan.outcome).toBe("succeeded");
        await new Promise((r) => setTimeout(r, 20));
      }
      throw new Error("the library's first scan never ended");
    } finally {
      await c.close();
    }
  };
  const makeRoot = (name = "footage"): string => {
    const root = join(tmp, name);
    mkdirSync(join(root, "clips"), { recursive: true });
    writeFileSync(join(root, "a.mov"), "x");
    writeFileSync(join(root, "clips", "b.mov"), "y");
    return root;
  };

  test("console_add_needs_tty_and_a_y", { timeout: 60_000 }, async () => {
    await start();
    const root = makeRoot();
    // Not a terminal: refused before anything is sent; a no adds nothing.
    const refused = await run(["library", "add", root], NOT_A_TERMINAL);
    expect(refused.code).toBe(7);
    expect(refused.err).toMatch(/^finisherd: CONSOLE_NEEDS_TTY: /);
    expect((await run(["library", "add", root], person("n"))).code).toBe(7);
    expect(await library()).toEqual([]);
    // Bad flags are usage errors (exit 2) before the terminal is asked.
    for (const argv of [["library"], ["library", "add"], ["library", "add", root, "--storage", "cloud"], ["library", "add", root, "--poll", "soon"], ["library", "add", root, "--full", "hourly"], ["library", "add", root, "--bandwidth", "fast"], ["library", "add", root, "--hydrate", "maybe"], ["library", "add", root, "--bogus"], ["library", "set", "x"], ["library", "set", "x", "--alias", "/a", "--no-aliases"], ["library", "rm"]]) {
      expect((await run(argv)).code, argv.join(" ")).toBe(2);
    }
  });

  test("console_add_starts_first_scan", { timeout: 90_000 }, async () => {
    await start();
    const root = makeRoot();
    const p = person();
    const r = await run(["library", "add", root, "--name", "Footage", "--storage", "local", "--exclude", "*.tmp", "--poll", "120", "--full", "weekly", "--hydrate", "--bandwidth", "20", "--alias", "/mnt/footage"], p);
    expect(r.code, r.err).toBe(0);
    expect(p.asked).toEqual(["Proceed? [y/N] "]);
    expect(p.shown.join("\n")).toContain("downloaded to be read"); // --hydrate was given: the screen says what it means
    const [lib] = await library();
    expect(lib).toMatchObject({ name: "Footage", hydrate: true, bandwidthMiBs: 20, aliases: ["/mnt/footage"] });
    const job = /job ([0-9a-z]{26})/.exec(r.out)?.[1];
    expect(job, r.out).toBeDefined();
    expect(r.out).toContain(lib!.id);
    // The scan runs: wait for it, then the files are in the catalog.
    const c = await connectProved(server!, "console");
    const waited = ok<{ jobs: Array<{ state: string }> }>(await c.call("jobs.wait", { ids: [job], timeoutMs: 60_000 }));
    expect(waited.jobs[0]!.state).toBe("succeeded");
    const listing = ok<{ files: Array<{ display: string }> }>(await c.call("library.files", { id: lib!.id }));
    expect(listing.files.map((f) => f.display)).toEqual(["a.mov"]);
    await c.close();
  });

  test("console_rm_set_hydrate_and_aliases", { timeout: 90_000 }, async () => {
    await start();
    const root = makeRoot();
    const added = await run(["library", "add", root, "--name", "Raw"]);
    expect(added.code).toBe(0);
    const id = (await library())[0]!.id;
    // `--accept-unmounted clips` names a folder the library must have scanned: wait for the first scan.
    const scan = /job ([0-9a-z]{26})/.exec(added.out)?.[1];
    expect(scan, added.out).toBeDefined();
    const watcher = await connectProved(server!, "console");
    expect(ok<{ jobs: Array<{ state: string }> }>(await watcher.call("jobs.wait", { ids: [scan], timeoutMs: 60_000 })).jobs[0]!.state).toBe("succeeded");
    await watcher.close();
    const set = (...argv: string[]) => run(["library", "set", "Raw", ...argv]);
    const p = person();
    const first = await run(["library", "set", "raw", "--hydrate", "on", "--bandwidth", "5", "--alias", "/mnt/a", "--alias", "/mnt/b"], p);
    expect(first.code, first.err).toBe(0);
    expect(p.asked).toEqual(["Proceed? [y/N] "]); // the human-only fields: y/N
    expect(first.out).toContain("Updated library Raw");
    expect(await library()).toMatchObject([{ id, hydrate: true, bandwidthMiBs: 5, aliases: ["/mnt/a", "/mnt/b"] }]);
    expect((await set("--hydrate", "off", "--bandwidth", "off", "--no-aliases")).code).toBe(0);
    const [off] = await library();
    expect(off).toMatchObject({ hydrate: false, aliases: [] });
    expect(off).not.toHaveProperty("bandwidthMiBs");
    // The stages a library runs, as the person's (`--stages` or `--default-stages`, not both): what turns a held stage on.
    expect((await set("--stages", "probe", "--default-stages")).code).toBe(2);
    const stages = person();
    const defaults = await run(["library", "set", "Raw", "--default-stages"], stages);
    expect(defaults.code, defaults.err).toBe(0);
    expect(stages.shown.join("\n")).toContain("runs the default stages, as yours");
    expect(await library()).toMatchObject([{ stages: [] }]);
    // Accepting: a directory that is no nested mount forgets nothing; an unknown one is refused; an
    // empty root is accepted harmlessly on a root that holds files.
    // Both can mark files missing, so they take the library's name typed back (as the server
    // knows it: `Raw`, though `raw` was given); a y or the name in other case is not enough.
    // The first scan has found `clips/` (a library's add answers before its scan ends).
    await scanned(id);
    const typing = person();
    const unmounted = await run(["library", "set", "raw", "--accept-unmounted", "clips"], typing);
    expect(unmounted.code, unmounted.err).toBe(0);
    expect(typing.asked).toEqual(["Type the library's name to confirm: "]);
    expect(typing.shown).toContain("To confirm, type the library's name: Raw");
    expect((await run(["library", "set", "Raw", "--accept-empty-root"], person("y", "raw", "RAW"))).err).toContain("CONFIRMATION_REQUIRED");
    expect(unmounted.out).toContain("nothing was forgotten");
    const missing = await set("--accept-unmounted", "nowhere");
    expect(missing.code).toBe(3);
    expect(missing.err).toContain("FILE_NOT_FOUND");
    expect((await set("--accept-empty-root")).code).toBe(0);
    const volume = person();
    expect((await run(["library", "set", "Raw", "--accept-volume"], volume)).code).toBe(0);
    expect(volume.asked).toEqual(["Proceed? [y/N] "]);
    // Removing takes the name typed back and forgets the library; the files stay.
    expect((await run(["library", "rm", "Raw"], person("y", ""))).code).toBe(7);
    expect(await library()).toHaveLength(1);
    const removing = person();
    const removed = await run(["library", "rm", "raw"], removing);
    expect(removed.code, removed.err).toBe(0);
    expect(removing.shown).toContain("To confirm, type the library's name: Raw");
    expect(removed.out).toContain("Removed library Raw.");
    expect(await library()).toEqual([]);
    expect(existsSync(join(root, "a.mov"))).toBe(true);
    expect((await run(["library", "rm", "raw"])).code).toBe(3);
    // From the CLI side the same fields are human-only: the console is the only way.
    const c = await connectProved(server!, "local");
    expect(codeOf(await c.call("library.set", { id: "raw", hydrate: true }))).toBe("HUMAN_ONLY");
    await c.close();
  });
});
