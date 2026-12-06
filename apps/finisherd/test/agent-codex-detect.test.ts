// Codex's detection, its `agent.providers` line and the sign-in commands (plan 7E Task 6,
// Decisions 1, 8, 11, 20, 21; Owner Q7(a)). Everything runs `fake-codex` (no real CLI, no sign-in).
import { appendFileSync, copyFileSync, statSync, truncateSync, utimesSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { hostname, tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import { AgentProvidersSuccess, type FinError, type ProviderInfo } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Schema } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { AgentAdmin } from "../src/agent/admin.ts";
import { ALLOWED_METHODS } from "../src/agent/codex/rpc.ts";
import { accountKey, accountsOf } from "../src/agent/cli/account.ts";
import { cliIdentity } from "../src/agent/cli/locate.ts";
import { AUTH_TTL_MS, accountAnswer, CODEX_CAPABILITIES, codexDetectionKept, compareCodexVersions, type CodexDetectDeps, codexProviderInfo, codexSigninCommands, codexSigninLines, detectCodex, invalidateCodexDetection, parseCodexVersion } from "../src/agent/codex/detect.ts";
import { providerLine } from "../src/agent/console.ts";
import { DETECT_FEATURES, disabledFeatures, pinnedFeatures } from "../src/agent/codex/launch.ts";
import { type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { codexFallbacks, codexPackageNative, codexSearch, codexSpec, locateCodex, provisionedNative, shimPackage } from "../src/agent/codex/locate.ts";
import { type HostFs, resolveCodeModeHost } from "../src/agent/codex/host-resolve.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { readAgentSettings } from "../src/agent/settings.ts";
import { runConsole } from "../src/console/main.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";
import { until } from "./support/jobs.ts";
import { ABSENT_HOME } from "./support/absent-home.ts";
import { detectionRefusal } from "../src/agent/codex/adapter.ts";
import { checkInitialize } from "../src/agent/codex/probe-check.ts";
import type { DeadlineTimer } from "../src/agent/codex/drift.ts";

const WIN = process.platform === "win32";
const FAKE = FAKE_CODEX;
/** CI (`FIN_REQUIRE_SERVER=1`): a missing fake fails instead of skipping. */
const NO_FAKE = !existsSync(FAKE) && process.env.FIN_REQUIRE_SERVER !== "1";
const PIN = pinnedCodexVersion();

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, res: process.env.FIN_RESOURCES_DIR };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready], ["FIN_RESOURCES_DIR", saved.res]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-detect-")));
});
afterEach(() => {
  invalidateCodexDetection();
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
/** The user's own Codex home these tests' finisherd names (`CODEX_HOME`, plan 7D Task 19). */
const codexHome = () => join(tmp, "codex-home");
const parent = () =>
  WIN
    ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CODEX_HOME: codexHome() }
    : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: ABSENT_HOME, LANG: "C.UTF-8", CODEX_HOME: codexHome() };

function sandboxDeps(): SessionSandboxDeps {
  const data = join(tmp, "data");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  mkdirSync(codexHome(), { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: parent(), hostRoot: join(tmp, "hosts") };
}

/** What the user's own `codex login` left: `auth.json` in their Codex home (the fake reads `account` from it). */
function signIn(_d: SessionSandboxDeps, account?: Record<string, unknown>): void {
  writeFileSync(join(codexHome(), "auth.json"), JSON.stringify({ account: account ?? {}, tokens: { access_token: "TOKEN-must-not-leak" } }));
}

/** `fake-codex` as `<dir>/codex` with its sidecar; `observed` records what it received. */
function installFake(name: string, o: { version?: string; script?: Record<string, unknown> } = {}): { bin: string; observed: string } {
  const dir = join(tmp, name);
  mkdirSync(dir, { recursive: true });
  const observed = join(dir, "observed.json");
  if (o.script !== undefined) writeFileSync(join(dir, "script.json"), JSON.stringify(o.script));
  const bin = installFakeCodex(dir, tmp, { observed, version: o.version ?? PIN, ...(o.script === undefined ? {} : { script: "script.json" }) });
  return { bin, observed };
}

const pinDeps = (bin: string | undefined): PinDeps => ({ env: bin === undefined ? {} : { FIN_CODEX_BIN: bin }, testHooks: true, version: PIN, exists: (p) => existsSync(p) });

// No login PATH and no fallback folders, and an empty own PATH: a Codex installed on this machine never answers a test.
const deps = (bin: string | undefined, over: Partial<CodexDetectDeps> = {}): CodexDetectDeps => ({ sandbox: sandboxDeps(), settings: () => ({ enabled: true }), pin: pinDeps(bin), pathEnv: "", ...over });

async function failure(e: Effect.Effect<unknown, FinError>): Promise<FinError> {
  const exit = await Effect.runPromiseExit(e);
  if (!Exit.isFailure(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit)}`);
  const err = exit.cause.reasons.map((r) => (r._tag === "Fail" ? r.error : undefined)).find((x) => x !== undefined);
  if (err === undefined) throw new Error(`no failure in ${String(exit.cause)}`);
  return err;
}

/** The detection steps' deadlines held: each fires only when the test calls its `fire`. */
function heldDeadlines(): { after: DeadlineTimer; live: () => { ms: number; fire: () => void }[] } {
  const armed: { ms: number; fire: () => void; live: boolean }[] = [];
  const after: DeadlineTimer = (ms, fire) => {
    const d = { ms, fire, live: true };
    armed.push(d);
    return () => void (d.live = false);
  };
  return { after, live: () => armed.filter((d) => d.live) };
}

const received = (observed: string): { method: string; params?: Record<string, unknown> }[] =>
  (JSON.parse(readFileSync(observed, "utf8")) as { received: { method: string; params?: Record<string, unknown> }[] }[]).flatMap((p) => p.received ?? []);

describe("detection", () => {
  test("not_installed_is_unavailable_with_the_install_hint (#874)", async () => {
    const e = await failure(detectCodex(deps(undefined)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", message: "Codex is not installed on this server", details: { harness: "codex", reason: "notOnPath" } });
    expect(e.fix).toContain("npm install -g @openai/codex");
    const info = await Effect.runPromise(codexProviderInfo(deps(undefined)));
    expect(info).toMatchObject({ harness: "codex", detected: false, enabled: true, problem: { code: "PROVIDER_UNAVAILABLE", fix: expect.stringContaining("install Codex") } });
  });

  test.skipIf(NO_FAKE)("drift_policy: the schema decides, not the version: identical runs quietly whatever version it reports (#874, 2026-11-30)", async () => {
    expect(parseCodexVersion("codex-cli 0.167.0\n")).toBe("0.167.0");
    const [maj, min, pat] = PIN.split(".").map(Number) as [number, number, number];
    // The fake writes the pin's own bundle (its `generate-json-schema`, run in the detect sandbox).
    for (const v of [PIN, `${maj}.${min + 1}.0`, `${maj}.${min}.${pat + 1}`, `${maj + 1}.0.0`, `${maj}.${min - 1}.0`, "0.0.1"]) {
      invalidateCodexDetection();
      const bin = installFake(`v${v}`, { version: v }).bin;
      const d = await Effect.runPromise(detectCodex(deps(bin)));
      expect(d, v).toMatchObject({ version: v, pinned: PIN });
      expect(d.untested, v).toBeUndefined();
      const info = await Effect.runPromise(codexProviderInfo(deps(bin)));
      expect(info, v).toMatchObject({ detected: true, version: v, supported: true });
      expect(info.warnings, v).toBeUndefined();
    }
  });

  test.skipIf(NO_FAKE)("drift_policy: additive runs with the warning naming what was added; approval, sandbox, removed and no schema are refused (#874)", async () => {
    const reference = JSON.parse(readFileSync(join(import.meta.dirname, "../../../vendor/codex", PIN, "schema-experimental/codex_app_server_protocol.schemas.json"), "utf8")) as { definitions: Record<string, Record<string, unknown>> };
    const v2 = reference.definitions.v2 as unknown as Record<string, { enum?: string[]; properties?: Record<string, unknown> }>;
    const variant = (change: (b: typeof reference) => void) => {
      const b = structuredClone(reference);
      change(b);
      return b;
    };
    // Additive only as the allowlist says (review of 8f5231eb5): a new definition.
    const additive = variant((b) => ((b.definitions.v2 as unknown as Record<string, unknown>).BrandNewThing = { type: "string" }));
    const v = "0.168.0";
    // Through the fake's own `generate-json-schema` (the production source): the additive bundle as a file.
    writeFileSync(join(tmp, "additive.json"), JSON.stringify(additive));
    const fake = installFake("additive", { version: v });
    writeFileSync(join(fake.bin, "..", "fake-codex.json"), JSON.stringify({ ...JSON.parse(readFileSync(join(fake.bin, "..", "fake-codex.json"), "utf8")), schema: "../additive.json" }));
    const d = await Effect.runPromise(detectCodex(deps(fake.bin)));
    expect(d).toMatchObject({ version: v, untested: true, added: ["v2/BrandNewThing"] });
    const info = await Effect.runPromise(codexProviderInfo(deps(fake.bin)));
    expect(info).toMatchObject({ supported: true, warnings: [{ code: "untestedVersion", message: `untested Codex version ${v}, tested with ${PIN}: its protocol adds v2/BrandNewThing`, details: { added: ["v2/BrandNewThing"] } }] });
    // A CLI without the command: refused, naming why.
    invalidateCodexDetection();
    const none = installFake("none", { version: v });
    writeFileSync(join(none.bin, "..", "fake-codex.json"), JSON.stringify({ ...JSON.parse(readFileSync(join(none.bin, "..", "fake-codex.json"), "utf8")), schema: "none" }));
    expect(await failure(detectCodex(deps(none.bin)))).toMatchObject({ code: "PROVIDER_VERSION", details: { reason: "noSchema", version: v, pinned: PIN } });
    expect(await Effect.runPromise(codexProviderInfo(deps(none.bin)))).toMatchObject({ detected: true, version: v, supported: false, problem: { code: "PROVIDER_VERSION", message: expect.stringMatching(/protocol schema/) } });
    // The injected source: approval, sandbox and removed are refused before the account read.
    for (const [name, schema, reason, changed] of [
      ["approval", variant((b) => (b.definitions.ReviewDecision as unknown as { oneOf: unknown[] }).oneOf.push({ type: "string", enum: ["maybe"] })), "approvalOrSandbox", ["ReviewDecision"]],
      ["sandbox", variant((b) => (b.definitions.v2 as unknown as typeof v2).SandboxMode!.enum!.push("anything")), "approvalOrSandbox", ["v2/SandboxMode"]],
      ["removed", variant((b) => delete (b.definitions.v2 as unknown as Record<string, unknown>).Turn), "incompatible", ["v2/Turn"]],
      ["no schema", undefined, "noSchema", undefined],
    ] as const) {
      invalidateCodexDetection();
      const f = installFake(`inj-${name.replace(" ", "-")}`, { version: v });
      const e = await failure(detectCodex(deps(f.bin, { schema: async () => schema })));
      expect(e, name).toMatchObject({ code: "PROVIDER_VERSION", details: { reason, version: v, pinned: PIN, ...(changed === undefined ? {} : { changed }) } });
      // Refused before the account read: no app server ran.
      expect(existsSync(f.observed) ? received(f.observed).map((m) => m.method) : [], name).not.toContain("account/read");
    }
  });

  test("version_syntax_is_semver (review of e1c555581): prerelease and build accepted, semver's order, no leading zeros", () => {
    for (const [out, v] of [["codex-cli 0.167.0", "0.167.0"], ["codex-cli 0.168.0-alpha.1", "0.168.0-alpha.1"], ["codex-cli 1.0.0+build.7", "1.0.0+build.7"], ["codex-cli 1.0.0-rc.1+g1a2b", "1.0.0-rc.1+g1a2b"]] as const) {
      expect(parseCodexVersion(`${out}\n`)).toBe(v);
    }
    for (const bad of ["codex-cli 0.167", "codex-cli 01.2.3", "codex-cli 1.02.3", "codex-cli 1.2.3-01", "codex-cli 1.2.3-", "codex-cli 1.2.3+", "codex-cli v1.2.3"]) {
      expect(() => parseCodexVersion(bad), bad).toThrow();
    }
    const order = ["0.167.0-alpha", "0.167.0-alpha.1", "0.167.0-alpha.beta", "0.167.0-beta.2", "0.167.0-beta.11", "0.167.0-rc.1", "0.167.0", "0.167.1", "0.168.0-alpha.1", "0.168.0"];
    for (let n = 1; n < order.length; n++) {
      expect(compareCodexVersions(order[n - 1]!, order[n]!), `${order[n - 1]} < ${order[n]}`).toBeLessThan(0);
      expect(compareCodexVersions(order[n]!, order[n - 1]!)).toBeGreaterThan(0);
    }
    expect(compareCodexVersions("0.167.0+a", "0.167.0+b")).toBe(0);
    // A prerelease newer than the pin is newer (it runs with the notice); one before the pin's release older.
    expect(compareCodexVersions("0.168.0-alpha.1", "0.167.0")).toBeGreaterThan(0);
    expect(compareCodexVersions("0.167.0-alpha.1", "0.167.0")).toBeLessThan(0);
    // The handshake reads the same syntax, by semver's equality.
    const init = (ua: string) => checkInitialize({ userAgent: ua, codexHome: "/h" } as never, "0.168.0-alpha.1+x", "/h");
    expect(init("codex_cli_rs/0.168.0-alpha.1+y (Linux)")).toBeNull();
    expect(init("codex_cli_rs/0.168.0-alpha.2 (Linux)")).toMatchObject({ code: "PROVIDER_VERSION" });
    expect(init("codex_cli_rs/0.168.00 (Linux)")).toMatchObject({ code: "PROVIDER_VERSION" });
  });

  test.skipIf(NO_FAKE)("drift_policy: a Codex whose protocol adds to the pin's and whose handshake fails is refused naming both versions (#874)", async () => {
    const [maj, min] = PIN.split(".").map(Number) as [number, number];
    const v = `${maj}.${min + 1}.0`;
    // A protocol that adds to the pin's: the handshake decides (an identical one is the pin's case below).
    const reference = JSON.parse(readFileSync(join(import.meta.dirname, "../../../vendor/codex", PIN, "schema-experimental/codex_app_server_protocol.schemas.json"), "utf8")) as { definitions: Record<string, unknown> };
    const additive = structuredClone(reference);
    (additive.definitions.v2 as Record<string, unknown>).BrandNewThing = { type: "string" };
    for (const [name, script, ms] of [["hang", { accountRead: "hang" }, 500], ["crash", { accountRead: "crash" }, undefined]] as const) {
      invalidateCodexDetection();
      const fake = installFake(name, { version: v, script });
      const d = deps(fake.bin, { schema: async () => additive, ...(ms === undefined ? {} : { timeoutMs: ms }) });
      signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
      // Reported as the pin's failed read is (review of e1c555581): `signedIn: null` and the problem, drift here.
      const got = await Effect.runPromise(detectCodex(d));
      expect(got, name).toMatchObject({ version: v, signedIn: null, untested: true, problem: { code: "PROVIDER_VERSION", details: { harness: "codex", version: v, pinned: PIN, reason: "handshake" } } });
      expect(got.problem?.message).toContain(`Codex ${v} does not answer as ${PIN}`);
      expect(detectionRefusal(got, d.sandbox.serverData, true)).toMatchObject({ code: "PROVIDER_VERSION" });
      expect(await Effect.runPromise(codexProviderInfo(d))).toMatchObject({ detected: true, version: v, supported: false, signedIn: null, problem: { code: "PROVIDER_VERSION" } });
    }
    // The pinned version's failed read: the same shape, its own problem.
    invalidateCodexDetection();
    const same = installFake("same-crash", { script: { accountRead: "crash" } });
    expect(await Effect.runPromise(detectCodex(deps(same.bin)))).toMatchObject({ version: PIN, signedIn: null, problem: { code: "PROVIDER_EXITED" } });
  });

  test.skipIf(NO_FAKE)("binary_changed: a file replaced between two detect steps is refused and nothing is kept under its old identity (#874, review of f8ae69812)", async () => {
    const reference = JSON.parse(readFileSync(join(import.meta.dirname, "../../../vendor/codex", PIN, "schema-experimental/codex_app_server_protocol.schemas.json"), "utf8")) as unknown;
    // Replaced (a new file renamed over it) as the detect sandbox opens, before `--version`; and
    // while its schema is asked, after `--version`, before `account/read`.
    const swap = (bin: string) => {
      const next = `${bin}.next`;
      copyFileSync(bin, next);
      appendFileSync(next, "\n");
      renameSync(next, bin);
    };
    // And changed in place with its mtime put back (review of ec8451e37): its ctime tells.
    const inPlace = (bin: string) => {
      const st = statSync(bin);
      appendFileSync(bin, "x");
      truncateSync(bin, st.size);
      utimesSync(bin, st.atime, st.mtime);
    };
    for (const step of ["version", "schema", "inPlace"] as const) {
      invalidateCodexDetection();
      const fake = installFake(`swap-${step}`);
      const real = realpathSync(fake.bin);
      const before = cliIdentity(real);
      let asked = 0;
      let swapped = false;
      const once = () => {
        if (!swapped) (step === "inPlace" ? inPlace : swap)(real);
        swapped = true;
      };
      const sandbox = sandboxDeps();
      const d = deps(fake.bin, {
        sandbox: step === "version" ? { ...sandbox, status: () => (once(), NOT_READY()) } : sandbox,
        schema: async () => {
          asked++;
          if (step !== "version") once();
          return reference;
        },
      });
      signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
      const e = await failure(detectCodex(d));
      expect(e, step).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } });
      expect(swapped, step).toBe(true);
      expect(asked, step).toBe(step === "version" ? 0 : 1);
      expect(codexDetectionKept(real, before), step).toBe(false);
      // The new file is checked afresh: detected, and kept under its own identity alone.
      const again = await Effect.runPromise(detectCodex(deps(fake.bin, { schema: async () => reference })));
      expect(again.identity, step).not.toEqual(before);
      expect(codexDetectionKept(real, again.identity), step).toBe(true);
      expect(codexDetectionKept(real, before), step).toBe(false);
    }
  });

  test.skipIf(NO_FAKE || WIN)("the_user's_codex_on_the_login_path, in_a_fallback_folder, by_the_setting (#874)", async () => {
    const fake = installFake("login-bin");
    const dir = join(fake.bin, "..");
    // Not on finisherd's own PATH; on the login shell's.
    const login = await Effect.runPromise(detectCodex(deps(undefined, { search: { loginPath: async () => `${dir}:/usr/bin` } })));
    expect(login).toMatchObject({ path: join(dir, "codex"), real: realpathSync(fake.bin), version: PIN });
    invalidateCodexDetection();
    // No PATH holds it: a fallback folder's.
    expect(codexFallbacks("linux", "/h", {})).toEqual(["/h/.local/bin/codex", "/opt/homebrew/bin/codex", "/usr/local/bin/codex", "/h/.npm-global/bin/codex"]);
    expect(codexFallbacks("linux", "/h", { NPM_CONFIG_PREFIX: "/p" }).at(-1)).toBe("/p/bin/codex");
    expect(codexFallbacks("win32", "C:\\Users\\u", { APPDATA: "C:\\Users\\u\\AppData\\Roaming" })).toEqual(["C:\\Users\\u\\AppData\\Roaming\\npm\\codex.exe", "C:\\Users\\u\\.local\\bin\\codex.exe"]);
    const local = installFake(join(".local", "bin"));
    const fallback = await Effect.runPromise(detectCodex(deps(undefined, { search: codexSearch("linux", { home: tmp, env: {} }) })));
    expect(fallback).toMatchObject({ path: local.bin, version: PIN });
    invalidateCodexDetection();
    // `agents.codex.path`, absolute or `~/`.
    const set = await Effect.runPromise(detectCodex(deps(undefined, { settings: () => ({ enabled: true, path: fake.bin }) })));
    expect(set.path).toBe(fake.bin);
    expect(await failure(detectCodex(deps(undefined, { settings: () => ({ enabled: true, path: "bin/codex" }) })))).toMatchObject({ details: { reason: "relativePath" } });
    // FIN_CODEX_BIN (test-hooks) still wins over the search.
    expect((await Effect.runPromise(detectCodex(deps(fake.bin, { search: { loginPath: async () => "/nowhere" } })))).path).toBe(fake.bin);
  });

  test.skipIf(NO_FAKE)("garbled_version_is_protocol", async () => {
    for (const line of ["0.167.0", "codex 0.167.0", "codex-cli 0.167.0 extra", "codex-cli v0.167.0", "codex-cli 0.167", ""]) {
      expect(() => parseCodexVersion(line), line).toThrow(expect.objectContaining({ code: "PROVIDER_PROTOCOL" }));
    }
    const garbled = installFake("garbled", { version: "two.one" }).bin;
    const e = await failure(detectCodex(deps(garbled)));
    expect(e).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "version" } });
    // The installed binary's own path (`codex.exe` on Windows, #710).
    expect(await Effect.runPromise(codexProviderInfo(deps(garbled)))).toMatchObject({ detected: true, problem: { code: "PROVIDER_PROTOCOL" } });
    if (WIN) return;
    const slow = join(tmp, "slow");
    mkdirSync(slow);
    writeFileSync(join(slow, "codex"), "#!/bin/sh\nexec sleep 30\n", { mode: 0o755 });
    writeFileSync(join(slow, "codex-code-mode-host"), "", { mode: 0o755 });
    // Its deadline held (`heldDeadlines`): fired once armed, so the sandbox's open is never timed.
    const deadlines = heldDeadlines();
    const pending = failure(detectCodex(deps(join(slow, "codex"), { timeoutMs: 300, after: deadlines.after })));
    await until(() => deadlines.live().length > 0);
    expect(deadlines.live().map((d) => d.ms)).toEqual([300]);
    deadlines.live()[0]!.fire();
    expect(await pending).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "timeout", step: "--version" } });
  });

  test.skipIf(NO_FAKE)("signed_in_from_account_read", async () => {
    const { bin } = installFake("acct");
    const d = deps(bin);
    // No auth.json: signed out, and no problem (`signedIn: false` is the whole answer).
    const out = await Effect.runPromise(codexProviderInfo(d));
    expect(out).toMatchObject({ detected: true, version: PIN, supported: true, signedIn: false });
    expect(out.accountHash).toBeUndefined();
    expect(out.problem).toBeUndefined();
    invalidateCodexDetection();
    // ChatGPT: signed in, the plan shown, the account only as its keyed hash.
    signIn(d.sandbox, { type: "chatgpt", email: "owner-7e@example.invalid", planType: "pro" });
    const plan = await Effect.runPromise(codexProviderInfo(d));
    expect(plan).toMatchObject({ signedIn: true, authMethod: "chatgpt", planType: "pro" });
    expect(plan.accountHash).toMatch(/^[0-9a-f]{8}$/);
    expect(plan.warnings).toBeUndefined();
    expect(JSON.stringify(plan)).not.toContain("example.invalid");
    invalidateCodexDetection();
    // An API key: signed in, recorded by method alone, with the accountUnidentified warning (Q7a).
    signIn(d.sandbox, { type: "apiKey" });
    const key = await Effect.runPromise(codexProviderInfo(d));
    expect(key).toMatchObject({ signedIn: true, authMethod: "apiKey", warnings: [{ code: "accountUnidentified" }] });
    expect(key.accountHash).toMatch(/^[0-9a-f]{8}$/);
    expect(key.accountHash).not.toBe(plan.accountHash);
    // The switch from the recorded ChatGPT account to a key is a change that waits (stops new sessions).
    expect(key.problem).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
    invalidateCodexDetection();
    // Bedrock and GCP are not v1 sign-ins.
    for (const type of ["amazonBedrock", "gcp"]) {
      signIn(d.sandbox, { type });
      const refused = await Effect.runPromise(codexProviderInfo(d));
      expect(refused, type).toMatchObject({ detected: true, problem: { code: "PROVIDER_AUTH" } });
      const e = await failure(detectCodex(d).pipe(Effect.flatMap((x) => (x.problem === undefined ? Effect.void : Effect.fail(x.problem)))));
      expect(e.details).toMatchObject({ reason: "unsupportedAccount", authMethod: type });
      invalidateCodexDetection();
    }
    // A type no pin names is "other", in the line and in the refusal's details alike.
    const odd = accountAnswer(d.sandbox.serverData, { type: "evil type<x>" } as never);
    expect(odd).toMatchObject({ signedIn: true, authMethod: "other", problem: { code: "PROVIDER_AUTH", details: { reason: "unsupportedAccount", authMethod: "other" } } });
    expect(JSON.stringify(odd)).not.toContain("evil");
  });

  test.skipIf(NO_FAKE)("providers_never_carry_label_or_token", async () => {
    const { bin } = installFake("label");
    const d = deps(bin);
    signIn(d.sandbox, { type: "chatgpt", email: "owner-label-7e1@example.invalid", planType: "plus" });
    const admin = new AgentAdmin({ serverData: d.sandbox.serverData, secrets: undefined, localPresets: {}, audit: () => undefined, codex: () => codexProviderInfo(d) });
    const answer = await Effect.runPromise(admin.providers(new Map(), () => true));
    const wire = JSON.stringify(Schema.encodeUnknownSync(AgentProvidersSuccess)(answer));
    for (const s of ["owner-label-7e1", "example.invalid", "TOKEN-must-not-leak"]) expect(wire, s).not.toContain(s);
    const line = answer.providers.find((p) => p.harness === "codex") as ProviderInfo;
    expect(line).toMatchObject({ detected: true, version: PIN, supported: true, signedIn: true, authMethod: "chatgpt", planType: "plus", enabled: true, capabilities: CODEX_CAPABILITIES });
    expect(line.account).toBeUndefined();
    expect(Object.keys(line).sort()).toEqual(["accountHash", "authMethod", "capabilities", "detected", "enabled", "harness", "path", "planType", "signedIn", "supported", "version"]);
  });

  test.skipIf(NO_FAKE)("detect_never_sends_refresh", async () => {
    const { bin, observed } = installFake("refresh");
    const d = deps(bin);
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    await Effect.runPromise(detectCodex(d));
    const got = received(observed);
    expect(got.map((r) => r.method)).toEqual(["initialize", "initialized", "account/read"]);
    for (const r of got) if (r.method !== "initialized") expect(ALLOWED_METHODS.has(r.method as never), r.method).toBe(true);
    expect(got.find((r) => r.method === "account/read")?.params ?? {}).not.toHaveProperty("refreshToken");
    expect(got[0]!.params).not.toHaveProperty("capabilities.experimentalApi");
  });

  test.skipIf(NO_FAKE)("cached_and_single_flight", async () => {
    const { bin, observed } = installFake("cache");
    const d = deps(bin);
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    await Promise.all([1, 2, 3].map(() => Effect.runPromise(detectCodex(d))));
    await Effect.runPromise(detectCodex(d));
    expect(received(observed).filter((r) => r.method === "account/read")).toHaveLength(1);
  });

  test.skipIf(NO_FAKE)("chatgpt_without_label_fails_closed", async () => {
    // A ChatGPT account whose `email` is null or empty is never identified: no hash, nothing recorded.
    for (const email of [null, ""]) {
      const { bin } = installFake(`nolabel-${email === null ? "null" : "empty"}`);
      const d = deps(bin);
      signIn(d.sandbox, { type: "chatgpt", email, planType: "plus" });
      const found = await Effect.runPromise(detectCodex(d));
      expect(found, String(email)).toMatchObject({ signedIn: true, authMethod: "chatgpt", problem: { code: "PROVIDER_ACCOUNT_CHANGED", details: { reason: "noAccountLabel" } } });
      expect(found.accountHash).toBeUndefined();
      const info = await Effect.runPromise(codexProviderInfo(d));
      expect(info).toMatchObject({ signedIn: true, problem: { code: "PROVIDER_ACCOUNT_CHANGED" } });
      expect(info.accountHash).toBeUndefined();
      expect(existsSync(join(d.sandbox.serverData, "agents", "codex-account.json"))).toBe(false);
      invalidateCodexDetection();
    }
  });

  test.skipIf(NO_FAKE)("failed_account_read_is_not_signed_in", async () => {
    // The fake's `accountRead: "crash"` exits after `initialize` without answering `account/read`.
    const crash = installFake("crash", { script: { accountRead: "crash" } });
    const d = deps(crash.bin);
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    const crashed = await Effect.runPromise(detectCodex(d));
    expect(crashed).toMatchObject({ version: PIN, signedIn: null, problem: { code: "PROVIDER_EXITED" } });
    expect(crashed.accountHash).toBeUndefined();
    const info = await Effect.runPromise(codexProviderInfo(d));
    expect(info).toMatchObject({ detected: true, signedIn: null, problem: { code: "PROVIDER_EXITED" } });
    expect(existsSync(join(d.sandbox.serverData, "agents", "codex-account.json"))).toBe(false);
    invalidateCodexDetection();
    // `accountRead: "hang"` never answers: the deadline kills the process. Held (`heldDeadlines`),
    // it fires once `account/read` is asked and unanswered, never by wall time: the sandbox's open
    // (the user's toolchains, the CLI home) takes seconds under load.
    const hang = installFake("hang", { script: { accountRead: "hang" } });
    const deadlines = heldDeadlines();
    const h = deps(hang.bin, { timeoutMs: 500, after: deadlines.after });
    signIn(h.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    let done = false;
    const running = Effect.runPromise(detectCodex(h)).finally(() => (done = true));
    const asked = () => {
      try {
        return existsSync(hang.observed) && received(hang.observed).some((r) => r.method === "account/read");
      } catch {
        return false; // The fake may be mid-write.
      }
    };
    await until(() => asked() && deadlines.live().length > 0);
    // Asked, unanswered, and nothing but its deadline (the configured 500 ms) ends it.
    expect(done).toBe(false);
    expect(deadlines.live().map((d) => d.ms)).toEqual([500]);
    deadlines.live()[0]!.fire();
    const hung = await running;
    expect(hung).toMatchObject({ signedIn: null, problem: { code: "PROVIDER_PROTOCOL", details: { reason: "timeout", step: "account/read" } } });
    const runs = JSON.parse(readFileSync(hang.observed, "utf8")) as { pid: number; argv: string[]; exit?: unknown }[];
    const server = runs.find((r) => r.argv.includes("app-server"))!;
    // Killed, not exited: the fake records no exit of its own, and the process is gone.
    expect(server.exit).toBeUndefined();
    expect(() => process.kill(server.pid, 0)).toThrow();
  });

  test.skipIf(NO_FAKE)("detect_runs_on_the_cli_home", async () => {
    // `accountRead: "hang"` holds the app-server open, so its CODEX_HOME can be looked at while it runs.
    const { bin, observed } = installFake("iso", { script: { accountRead: "hang" } });
    const d = deps(bin, { timeoutMs: 4_000 });
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    const running = Effect.runPromise(detectCodex(d));
    // The fake may be mid-write (a process record before its `received`, or a partial file).
    const reading = () => {
      try {
        return existsSync(observed) && received(observed).some((r) => r.method === "account/read");
      } catch {
        return false;
      }
    };
    await until(reading);
    // The app-server runs on the user's own Codex home (plan 7D Task 19: `finisherd`'s
    // `CODEX_HOME`), and nothing is linked into the host sandbox's directory.
    const homes: string[] = [];
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        if (e.name === "auth.json") homes.push(dir);
        else if (e.isDirectory()) walk(join(dir, e.name));
      }
    };
    walk(join(d.sandbox.serverData, "agents"));
    expect(homes).toEqual([]);
    await running;
    const runs = JSON.parse(readFileSync(observed, "utf8")) as { argv: string[]; flags: { strictConfig: boolean; config: Record<string, string>; disable: string[] } }[];
    const server = runs.find((r) => r.argv.includes("app-server"))!;
    // The user's `config.toml` may hold keys the pin does not know: no `--strict-config` (the
    // probe's only), and none of the overrides the 2026-11-14 decision removed.
    expect(server.flags.strictConfig).toBe(false);
    expect(server.flags.config).toEqual({ check_for_update_on_startup: "false", project_doc_max_bytes: "0", "agents.enabled": "false" });
    // Decision 6's `off` rows, and (Task 9S) Codex's shell, its snapshot and the guardian: the
    // short app server runs no turn, so it is a role without commands in manual mode. The user's
    // hooks, plugins and apps are theirs to switch.
    expect(server.flags.disable).toEqual(disabledFeatures(pinnedFeatures(PIN), DETECT_FEATURES));
    expect(DETECT_FEATURES).toEqual({ commands: false, mode: "manual" });
    for (const f of ["shell_tool", "unified_exec", "shell_snapshot", "guardian_approval", "multi_agent", "daemon_auto_start"]) expect(server.flags.disable, f).toContain(f);
    for (const f of ["hooks", "plugins", "apps"]) expect(server.flags.disable, f).not.toContain(f);
  });

  test.skipIf(NO_FAKE)("stale_cache_never_clears_pending_change", async () => {
    const { bin, observed } = installFake("stale");
    let now = 1_000_000;
    const d = deps(bin, { now: () => now });
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    const first = await Effect.runPromise(codexProviderInfo(d));
    expect(first.problem).toBeUndefined();
    const data = d.sandbox.serverData;
    const accounts = accountsOf(data, "codex");
    const b = accounts.hashOf({ signedIn: true, authMethod: "chatgpt", label: "b@example.invalid" }, accountKey(data));
    // An instance's own `account/read` saw another account: the change waits.
    expect(accounts.record(b, "chatgpt").changed).toBe(true);
    // Detection's cached answer (the earlier account, within AUTH_TTL_MS) leaves it waiting.
    const cached = await Effect.runPromise(codexProviderInfo(d));
    expect(received(observed).filter((r) => r.method === "account/read")).toHaveLength(1);
    expect(cached.problem).toMatchObject({ code: "PROVIDER_ACCOUNT_CHANGED" });
    expect(cached.accountHash).toBe(b);
    expect(accounts.pending()).toBe(b);
    // A fresh read, begun after the change was seen, that names the recorded account: nothing waits.
    await new Promise((r) => setTimeout(r, 5));
    now += AUTH_TTL_MS + 1;
    const fresh = await Effect.runPromise(codexProviderInfo(d));
    expect(received(observed).filter((r) => r.method === "account/read")).toHaveLength(2);
    expect(fresh.problem).toBeUndefined();
    expect(fresh.accountHash).toBe(first.accountHash);
    expect(accounts.pending()).toBeUndefined();
  });

  test.skipIf(NO_FAKE)("switching_home_within_the_ttl_reads_again (review of e1c555581): the account answer is the home's", async () => {
    const { bin, observed } = installFake("homes");
    const d = deps(bin, { now: () => 1_000_000 });
    signIn(d.sandbox, { type: "chatgpt", email: "a@example.invalid", planType: "plus" });
    const other = join(tmp, "codex-home-b");
    mkdirSync(other, { recursive: true, mode: 0o700 });
    writeFileSync(join(other, "auth.json"), JSON.stringify({ account: { type: "apiKey" }, tokens: { access_token: "TOKEN-must-not-leak" } }));
    const reads = () => received(observed).filter((r) => r.method === "account/read").length;
    expect((await Effect.runPromise(detectCodex(d))).authMethod).toBe("chatgpt");
    expect((await Effect.runPromise(detectCodex(d))).authMethod).toBe("chatgpt");
    expect(reads()).toBe(1);
    // Another home within AUTH_TTL_MS: read again, never the first home's answer.
    const atB = { ...d, sandbox: { ...d.sandbox, parent: { ...d.sandbox.parent, CODEX_HOME: other } } };
    expect((await Effect.runPromise(detectCodex(atB))).authMethod).toBe("apiKey");
    expect(reads()).toBe(2);
  });

  test.skipIf(NO_FAKE)("providers_text_shows_plan_and_warnings", async () => {
    const { bin } = installFake("text");
    const d = deps(bin);
    signIn(d.sandbox, { type: "apiKey" });
    const key = providerLine(await Effect.runPromise(codexProviderInfo(d)));
    expect(key[0]).toContain("signed in (apiKey)");
    expect(key.slice(1)).toEqual([expect.stringMatching(/^ {2}warning: accountUnidentified: Codex is signed in with an API key/), expect.stringMatching(/^ {2}fix: sign in with a ChatGPT account/)]);
    invalidateCodexDetection();
    signIn(d.sandbox, { type: "chatgpt", email: "owner-text-7e@example.invalid", planType: "pro" });
    const plan = providerLine(await Effect.runPromise(codexProviderInfo(d)));
    expect(plan[0]).toContain("signed in (chatgpt, plan pro)");
    expect(plan.join("\n")).not.toContain("example.invalid");
  });

  test("enabled_by_default_explicit_false_turns_it_off", async () => {
    const d = sandboxDeps();
    const settings = (v: unknown) => writeFileSync(join(d.serverData, "settings.json"), JSON.stringify(v));
    // Owner 2026-11-16 "ship": both CLIs on when nothing says otherwise.
    expect(readAgentSettings(d.serverData).settings.codex).toEqual({ enabled: true });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: true });
    settings({ agents: { codex: { idleCloseS: 60 } } });
    expect(readAgentSettings(d.serverData).settings.codex).toEqual({ enabled: true, idleCloseS: 60 });
    settings({ agents: { codex: { enabled: false } } });
    expect(readAgentSettings(d.serverData).settings.codex).toEqual({ enabled: false });
    // An unusable value is reported and fails closed.
    settings({ agents: { codex: { enabled: "yes", idleCloseS: 0, chargePlanMoney: 1 } } });
    const bad = readAgentSettings(d.serverData);
    expect(bad.settings.codex).toEqual({ enabled: false });
    expect(bad.error).toMatch(/agents\.codex\.enabled.*agents\.codex\.chargePlanMoney.*agents\.codex\.idleCloseS|agents\.codex\.enabled/);
    settings({ agents: { codex: [] } });
    expect(readAgentSettings(d.serverData).settings.codex).toEqual({ enabled: false });
    settings({ agents: { codex: { enabled: true, idleCloseS: 60, chargePlanMoney: true } } });
    expect(readAgentSettings(d.serverData).settings.codex).toEqual({ enabled: true, idleCloseS: 60, chargePlanMoney: true });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: true });
    if (NO_FAKE) return;
    // Explicitly off: the line says so and the binary is never run.
    settings({ agents: { codex: { enabled: false } } });
    const { bin, observed } = installFake("off");
    const info = await Effect.runPromise(codexProviderInfo({ sandbox: d, pin: pinDeps(bin) }));
    expect(info).toMatchObject({ harness: "codex", detected: true, enabled: false, problem: { code: "PROVIDER_UNAVAILABLE", message: "Codex is off on this server", fix: "set agents.codex.enabled to true in settings.json" } });
    expect(existsSync(observed)).toBe(false);
    expect(info.signedIn).toBeUndefined();
    // With no setting it is on, and detection runs it.
    writeFileSync(join(d.serverData, "settings.json"), "{}");
    const on = await Effect.runPromise(codexProviderInfo({ sandbox: d, pin: pinDeps(bin) }));
    expect(on).toMatchObject({ harness: "codex", detected: true, enabled: true, version: PIN });
    expect(existsSync(observed)).toBe(true);
  });
});

describe("signin", () => {
  test("signin_prints_and_runs_nothing", async () => {
    const data = join(tmp, "server data");
    mkdirSync(data, { mode: 0o700 });
    const dir = join(tmp, "it's res", "codex", `${process.platform}-${process.arch}`);
    mkdirSync(dir, { recursive: true });
    const path = join(dir, WIN ? "codex.exe" : "codex");
    const marker = join(tmp, "ran");
    writeFileSync(path, WIN ? "" : `#!/bin/sh\necho "$@" >> '${marker}'\n`, { mode: 0o755 });
    writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { codex: { path } } }));
    const lines: string[] = [];
    const errs: string[] = [];
    const output = { out: (s: string) => void lines.push(s), err: (s: string) => void errs.push(s) };
    expect(await runConsole(["provider", "signin", "codex", "--server-data", data], { output }), errs.join("\n")).toBe(0);
    const text = lines.join("\n");
    // On by default (owner 2026-11-16 "ship"): no "off" line.
    expect(text).not.toContain("Codex is off on this server");
    expect(existsSync(marker)).toBe(false);
    expect(existsSync(join(data, "providers"))).toBe(false);
    expect(text).toContain("login");
    expect(text).toContain("--device-auth");
    // The CLI's own sign-in into its own home (spec §8.6.1): no store, umask or directory.
    // A home variable only for the home the server chooses when it is not the default (review of
    // e1c555581: the test run's own `CODEX_HOME`); nothing else is set up.
    const env = process.env.CODEX_HOME;
    for (const gone of ["cli_auth_credentials_store", ...(env === undefined ? ["CODEX_HOME=", "$env:CODEX_HOME"] : []), "providers", "umask", "mkdir", "chmod", "New-Item"]) expect(text, gone).not.toContain(gone);
    if (!WIN) {
      const q = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
      const h = env === undefined ? "" : `CODEX_HOME=${q(env)} `;
      expect(text).toContain(`-u OPENAI_PROJECT_ID ${h}${q(path)} login\n`);
      expect(text).toContain(`-u OPENAI_PROJECT_ID ${h}${q(path)} login --device-auth`);
      for (const v of ["OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN", "OPENAI_BASE_URL"]) expect(text, v).toContain(`-u ${v}`);
      lines.length = 0;
      expect(await runConsole(["provider", "signout", "codex", "--server-data", data], { output })).toBe(0);
      const out = lines.join("\n");
      expect(out).toContain(`-u OPENAI_PROJECT_ID ${h}${q(path)} logout`);
      expect(out).not.toContain("--device-auth");
    }
    expect(existsSync(marker)).toBe(false);
    // The test's own folders are temporary ones (TEMP may lie in the user's profile): its own tmp,
    // the run's `CODEX_HOME` and the CLI-homes folder it lies in (`vitest.config.ts`).
    let rest = text.replaceAll(tmp, "");
    for (const own of [env, process.env.FIN_TEST_CLI_HOMES]) if (own !== undefined && own !== "") rest = rest.replaceAll(own, "");
    for (const name of [hostname(), userInfo().username]) if (name.length > 2) expect(rest, name).not.toContain(name);
  });

  test("signin_refused_when_not_installed", async () => {
    const data = join(tmp, "data2");
    mkdirSync(data, { mode: 0o700 });
    // No test override and nothing on PATH or in the fallback folders.
    const e = await codexSigninLines(data, "login", { pin: pinDeps(undefined), settings: { enabled: true }, pathEnv: "", search: {}, home: null }).then(
      () => undefined,
      (x: unknown) => x as FinError,
    );
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "notOnPath" } });
    expect(existsSync(join(data, "providers"))).toBe(false);
  });

  test("signin_commands_golden_unix", () => {
    const i = { path: "/opt/it's fin/codex", platform: "linux" as const };
    const env = "env -u OPENAI_API_KEY -u CODEX_API_KEY -u CODEX_ACCESS_TOKEN -u OPENAI_BASE_URL -u OPENAI_ORG_ID -u OPENAI_PROJECT_ID";
    const run = `${env} '/opt/it'\\''s fin/codex'`;
    const where = "# It signs in the Codex home finisherd runs on: agents.codex.home, else CODEX_HOME from finisherd's or your login shell's environment, else ~/.codex (set it here the same way).";
    expect(codexSigninCommands("login", i)).toEqual([
      "# Run in sh, bash or zsh on this server, as the account that runs finisherd.",
      where,
      "# Sign in with a browser (a ChatGPT account, or an API key it offers):",
      `${run} login`,
      "# Or, on a headless server, with a device code:",
      `${run} login --device-auth`,
    ]);
    expect(codexSigninCommands("logout", { ...i, enabled: false })).toEqual([
      "# Run in sh, bash or zsh on this server, as the account that runs finisherd.",
      "# Codex is off on this server: sessions start on it once agents.codex.enabled is true in settings.json.",
      where,
      `${run} logout`,
    ]);
  });

  test("signin_commands_name_a_chosen_home (review of e1c555581)", () => {
    const unix = codexSigninCommands("login", { path: "/opt/codex", platform: "linux", home: "/srv/it's codex" });
    expect(unix).toContain("env -u OPENAI_API_KEY -u CODEX_API_KEY -u CODEX_ACCESS_TOKEN -u OPENAI_BASE_URL -u OPENAI_ORG_ID -u OPENAI_PROJECT_ID CODEX_HOME='/srv/it'\\''s codex' '/opt/codex' login");
    const ps = codexSigninCommands("logout", { path: "C:\\codex.exe", platform: "win32", home: "D:\\O'Neil\\codex" });
    const set = "$env:CODEX_HOME = 'D:\\O''Neil\\codex'";
    expect(ps).toContain(set);
    expect(ps.indexOf(set)).toBeLessThan(ps.indexOf("& 'C:\\codex.exe' logout"));
    // The default home: no variable.
    expect(codexSigninCommands("login", { path: "/opt/codex", platform: "linux" }).join("\n")).not.toContain("CODEX_HOME=");
  });

  test("signin_commands_powershell_quotes", () => {
    // On any host: the printer's Windows form, with `'` and U+2019 in the path (each doubled).
    const login = codexSigninCommands("login", { path: "C:\\Users\\O'Neil\\codex.exe", platform: "win32" });
    const exe = "'C:\\Users\\O''Neil\\codex.exe'";
    expect(login).toEqual([
      "# Run in a new PowerShell window on this server, as the account that runs finisherd (it changes that window's environment).",
      "# It signs in the Codex home finisherd runs on: agents.codex.home, else CODEX_HOME from finisherd's or your login shell's environment, else ~/.codex (set it here the same way).",
      "Remove-Item Env:OPENAI_API_KEY, Env:CODEX_API_KEY, Env:CODEX_ACCESS_TOKEN, Env:OPENAI_BASE_URL, Env:OPENAI_ORG_ID, Env:OPENAI_PROJECT_ID -ErrorAction SilentlyContinue",
      "# Sign in with a browser (a ChatGPT account, or an API key it offers):",
      `& ${exe} login`,
      "# Or, on a headless server, with a device code:",
      `& ${exe} login --device-auth`,
    ]);
    const logout = codexSigninCommands("logout", { path: "C:\\Users\\O\u2019Neil\\codex.exe", platform: "win32" });
    expect(logout).toContain("& 'C:\\Users\\O\u2019\u2019Neil\\codex.exe' logout");
    expect(logout.join("\n")).not.toMatch(/New-Item|CODEX_HOME =|cli_auth_credentials_store/);
  });
});

describe("where the user's Codex is (#874)", () => {
  const set = (...f: string[]) => (p: string) => f.includes(p);
  test("an_npm_launcher_maps_to_its_platform_package's_native_binary", async () => {
    const spec = codexSpec("x64");
    const pkg = "/g/lib/node_modules/@openai/codex";
    const native = "/g/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex";
    const realpath = (p: string) => (p === "/g/bin/codex" ? `${pkg}/bin/codex.js` : p);
    const found = await locateCodex({ ownPath: "/g/bin", platform: "linux", isFile: set("/g/bin/codex", native), realpath }, spec);
    expect(found.path).toBe(native);
    // Nested under the package (an older npm) or its own `vendor/`.
    const nested = `${pkg}/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex`;
    expect(codexPackageNative(pkg, "linux", "x64", set(nested))).toBe(nested);
    // A launcher whose package holds no native build is passed over for a later native one.
    expect((await locateCodex({ ownPath: "/g/bin:/n", platform: "linux", isFile: set("/g/bin/codex", "/n/codex"), realpath }, spec)).path).toBe("/n/codex");
    await expect(locateCodex({ ownPath: "/g/bin", platform: "linux", isFile: set("/g/bin/codex"), realpath }, spec)).rejects.toMatchObject({ details: { reason: "npmShim" } });
  });

  test("a_pnpm_or_mise_shell_shim_maps_to_the_native_binary_of_the_package_it_starts", async () => {
    const shim = "/m/node_modules/.bin/codex";
    const text = '#!/bin/sh\n# aube-bin-shim v2 target=../.mise/@openai+codex@1.0.0/node_modules/@openai/codex/bin/codex.js\nexec node "$basedir/../.mise/@openai+codex@1.0.0/node_modules/@openai/codex/bin/codex.js" "$@"\n';
    expect(shimPackage(shim, () => text)).toBe("/m/node_modules/.mise/@openai+codex@1.0.0/node_modules/@openai/codex");
    const native = "/m/node_modules/.mise/@openai+codex@1.0.0/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex";
    const spec = codexSpec("x64", (p) => (p === shim ? text : ""));
    expect((await locateCodex({ ownPath: "/m/node_modules/.bin", platform: "linux", isFile: set(shim, native) }, spec)).path).toBe(native);
    // A script that starts no Codex package, or a binary: itself.
    expect(shimPackage(shim, () => "#!/bin/sh\nexec /opt/codex \"$@\"\n")).toBeUndefined();
    expect(shimPackage(shim, () => "\u007fELF")).toBeUndefined();
    expect((await locateCodex({ ownPath: "/m/node_modules/.bin", platform: "linux", isFile: set(shim) }, spec)).path).toBe(shim);
  });

  test("a_provisioned_macOS_package's_launcher_maps_to_its_bundle's_binary", async () => {
    // Upstream `provisioned_macos_cli_package.py` (rust-v0.167.0): `bin/codex` is a shell launcher
    // exec'ing `../CodexCLI.app/Contents/MacOS/codex`; helpers (the host) sit in `bin`.
    const launcher = "/p/bin/codex";
    const native = "/p/CodexCLI.app/Contents/MacOS/codex";
    const text = '#!/bin/sh\nset -eu\nexec "$bin_dir/../CodexCLI.app/Contents/MacOS/codex" "$@"\n';
    const spec = codexSpec("arm64", (p) => (p === launcher ? text : ""), (p) => p === "/p/codex-package.json");
    const found = await locateCodex({ ownPath: "/p/bin", platform: "darwin", isFile: set(launcher, native) }, spec);
    expect(found.path).toBe(native);
    expect(found.real).toBe(native);
    // Recognised by layout alone: its manifest and the bundle's binary there, on macOS.
    expect(provisionedNative(launcher, set(native), "darwin", () => false)).toBeUndefined();
    expect(provisionedNative(launcher, set(), "darwin", () => true)).toBeUndefined();
    expect(provisionedNative(launcher, set(native), "linux", () => true)).toBeUndefined();
    expect(provisionedNative("/p/other/codex", set("/p/CodexCLI.app/Contents/MacOS/codex"), "darwin", () => true)).toBeUndefined();
    // Not the launcher's package: an ordinary `bin/codex` stays itself.
    expect((await locateCodex({ ownPath: "/p/bin", platform: "darwin", isFile: set(launcher) }, spec)).path).toBe(launcher);
    // The host Codex started there resolves as its own `current_exe` would: the package's `bin`.
    const H = "codex-code-mode-host";
    const files = new Set([native, "/p/codex-package.json", `/p/bin/${H}`, launcher]);
    const dirs = new Set(["/p", "/p/bin"]);
    const fs: HostFs = { isFile: (p) => files.has(p), isDir: (p) => dirs.has(p), read: (p) => (p === "/p/codex-package.json" ? '{"version":"0.167.0"}' : undefined), realpath: (p) => p, exists: (p) => files.has(p) || dirs.has(p) };
    expect(resolveCodeModeHost(found.real, "darwin", undefined, fs)).toMatchObject({ path: `/p/bin/${H}`, found: true, layout: { packageDir: "/p", binDir: "/p/bin" } });
  });

  test("windows_npm_shim_maps_to_codex.exe_and_.exe_comes_first", async () => {
    const spec = codexSpec("x64");
    const npm = "C:\\Users\\u\\AppData\\Roaming\\npm";
    const exe = `${npm}\\node_modules\\@openai\\codex\\node_modules\\@openai\\codex-win32-x64\\vendor\\x86_64-pc-windows-msvc\\bin\\codex.exe`;
    expect((await locateCodex({ ownPath: npm, platform: "win32", isFile: set(`${npm}\\codex.cmd`, `${npm}\\codex.ps1`, exe) }, spec)).path).toBe(exe);
    expect((await locateCodex({ ownPath: "C:\\a", platform: "win32", isFile: set("C:\\a\\codex.com", "C:\\a\\codex.exe") }, spec)).path).toBe("C:\\a\\codex.exe");
    // The fallback `%APPDATA%\npm` is searched the same way.
    const search = codexSearch("win32", { home: "C:\\Users\\u", env: { APPDATA: "C:\\Users\\u\\AppData\\Roaming" }, registry: async () => undefined });
    expect((await locateCodex({ ownPath: "", platform: "win32", isFile: set(`${npm}\\codex.cmd`, exe), search }, spec)).path).toBe(exe);
  });
});
