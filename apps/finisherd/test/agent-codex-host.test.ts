// Codex's code-mode host in the user's own install (#831, owner decision of 2026-11-30; spec 7
// §4.6, `codex/host.ts`): detection refuses a Codex whose host is missing, not a file, beside a
// link instead of its target, untrusted or from another release, with the repair; nothing of the
// Codex runs then. Everything runs `fake-codex` (no real CLI, no sign-in).
import { appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type CodexDetectDeps, codexProviderInfo, detectCodex, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { checkCodeModeHost, checkCodeModeHostVersion, checkHostProbed, codeModeHostName, codeModeHostPath, codexRepair } from "../src/agent/codex/host.ts";
import { type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { providerLine } from "../src/agent/console.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";
import { located } from "./support/located.ts";

const WIN = process.platform === "win32";
const NO_FAKE = !existsSync(FAKE_CODEX) && process.env.FIN_REQUIRE_SERVER !== "1";
const PIN = pinnedCodexVersion();
const HOST = codeModeHostName(process.platform);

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
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-host-")));
});
afterEach(() => {
  invalidateCodexDetection();
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const codexHome = () => join(tmp, "codex-home");

function sandboxDeps(): SessionSandboxDeps {
  const data = join(tmp, "data");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  mkdirSync(codexHome(), { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  const parent = WIN ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CODEX_HOME: codexHome() } : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: "/home/u", LANG: "C.UTF-8", CODEX_HOME: codexHome() };
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
}

/** `fake-codex` as `<tmp>/<name>/codex`, with its host stand-in; `observed` records what it ran. */
function installFake(name: string, version = PIN): { bin: string; dir: string; observed: string } {
  const dir = join(tmp, name);
  mkdirSync(dir, { recursive: true, mode: 0o755 });
  const observed = join(dir, "observed.json");
  return { bin: installFakeCodex(dir, tmp, { observed, version }), dir, observed };
}

const pinDeps = (bin: string | undefined): PinDeps => ({ env: bin === undefined ? {} : { FIN_CODEX_BIN: bin }, testHooks: true, version: PIN, exists: (p) => existsSync(p) });
const deps = (bin: string | undefined, over: Partial<CodexDetectDeps> = {}): CodexDetectDeps => ({ sandbox: sandboxDeps(), settings: () => ({ enabled: true }), pin: pinDeps(bin), pathEnv: "", ...over });
/** The user's Codex at `path` found by the search (`agents.codex.path`): the real trust check runs. */
const searched = (path: string): CodexDetectDeps => deps(undefined, { settings: () => ({ enabled: true, path }) });

async function failure(e: Effect.Effect<unknown, FinError>): Promise<FinError> {
  const exit = await Effect.runPromiseExit(e);
  if (!Exit.isFailure(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit)}`);
  const err = exit.cause.reasons.map((r) => (r._tag === "Fail" ? r.error : undefined)).find((x) => x !== undefined);
  if (err === undefined) throw new Error(`no failure in ${String(exit.cause)}`);
  return err;
}

describe("the code-mode host beside the user's Codex (#831)", () => {
  test.skipIf(NO_FAKE)("missing_host_is_refused_with_the_repair_and_nothing_runs", async () => {
    const fake = installFake("missing");
    const host = join(fake.dir, HOST);
    unlinkSync(host);
    const e = await failure(detectCodex(deps(fake.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "codeModeHostMissing", at: host } });
    expect(e.message).toContain(host);
    expect(e.fix).toContain("update or repair your Codex install");
    expect(e.fix).toContain("npm install -g @openai/codex@latest");
    // Nothing of this Codex ran: not `--version`, not the schema, not the account read, no session.
    expect(existsSync(fake.observed)).toBe(false);
    // The providers line: Codex is found, the problem and its fix are shown.
    const info = await Effect.runPromise(codexProviderInfo(deps(fake.bin)));
    expect(info).toMatchObject({ detected: true, problem: { code: "PROVIDER_UNAVAILABLE", message: e.message, fix: e.fix } });
    const text = providerLine({ ...info, ...(info.problem === undefined ? {} : { error: info.problem }) });
    expect(text[0]).toContain(`PROVIDER_UNAVAILABLE: ${e.message}`);
    expect(text[1]).toBe(`  fix: ${e.fix}`);
    // With the host back, it runs.
    writeFileSync(host, "", { mode: 0o755 });
    invalidateCodexDetection();
    const d = await Effect.runPromise(detectCodex(deps(fake.bin)));
    expect(d).toMatchObject({ version: PIN, host: { path: host, real: host } });
  });

  test.skipIf(NO_FAKE)("a_directory_named_like_the_host_is_no_host", async () => {
    const fake = installFake("dir");
    const host = join(fake.dir, HOST);
    unlinkSync(host);
    mkdirSync(host);
    expect(await failure(detectCodex(deps(fake.bin)))).toMatchObject({ details: { reason: "codeModeHostMissing", at: host } });
    expect(existsSync(fake.observed)).toBe(false);
  });

  test.skipIf(NO_FAKE || WIN)("the_host_is_looked_for_beside_the_link's_target_not_the_link", async () => {
    const fake = installFake("target");
    unlinkSync(join(fake.dir, HOST));
    // `<tmp>/bin/codex` links to the install; the host sits beside the link only.
    const bin = join(tmp, "bin");
    mkdirSync(bin, { mode: 0o755 });
    symlinkSync(fake.bin, join(bin, "codex"));
    writeFileSync(join(bin, HOST), "", { mode: 0o755 });
    for (const d of [deps(join(bin, "codex")), searched(join(bin, "codex"))]) {
      invalidateCodexDetection();
      expect(await failure(detectCodex(d))).toMatchObject({ details: { reason: "codeModeHostMissing", at: join(fake.dir, HOST) } });
    }
    // Beside the target, it is found through the link.
    writeFileSync(join(fake.dir, HOST), "", { mode: 0o755 });
    invalidateCodexDetection();
    expect(await Effect.runPromise(detectCodex(searched(join(bin, "codex"))))).toMatchObject({ real: fake.bin, host: { real: join(fake.dir, HOST) } });
  });

  test.skipIf(NO_FAKE || WIN)("an_untrusted_host_is_refused_as_an_untrusted_codex_would_be", async () => {
    const fake = installFake("trust");
    const host = join(fake.dir, HOST);
    // Trusted (the user's own, 0755, in the user's own folders): it runs.
    expect(await Effect.runPromise(detectCodex(searched(fake.bin)))).toMatchObject({ host: { path: host, identity: expect.anything() } });
    // Writable by other users: anyone could swap what Codex starts.
    chmodSync(host, 0o777);
    invalidateCodexDetection();
    const e = await failure(detectCodex(searched(fake.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostUntrusted", at: host } });
    expect(e.message).toContain("is writable by other users");
    expect(e.fix).toContain("update or repair your Codex install");
    // A link to a host in an untrusted folder: every hop is checked.
    chmodSync(host, 0o755);
    const open = join(tmp, "open");
    mkdirSync(open);
    chmodSync(open, 0o777);
    writeFileSync(join(open, HOST), "", { mode: 0o755 });
    unlinkSync(host);
    symlinkSync(join(open, HOST), host);
    invalidateCodexDetection();
    expect(await failure(detectCodex(searched(fake.bin)))).toMatchObject({ details: { reason: "codeModeHostUntrusted" } });
    // Owned by another user, via detection's trust seam (a test cannot chown): the same answer as for `codex`.
    unlinkSync(host);
    writeFileSync(host, "", { mode: 0o755 });
    const other = (p: string) => (p === host ? `${p} is owned by another user (uid 4242)` : undefined);
    invalidateCodexDetection();
    const owned = await failure(detectCodex(deps(undefined, { settings: () => ({ enabled: true, path: fake.bin }), trust: other })));
    expect(owned).toMatchObject({ details: { reason: "codeModeHostUntrusted", at: host } });
    expect(owned.message).toContain("owned by another user");
  });

  test.skipIf(NO_FAKE || WIN)("a_host_from_another_release_is_a_mismatch (codex-package.json)", async () => {
    // npm's platform package layout: `<pkg>/codex-package.json` beside `bin/{codex,codex-code-mode-host}`.
    const pkg = join(tmp, "vendor", "x86_64-unknown-linux-musl");
    const fake = installFake(join("vendor", "x86_64-unknown-linux-musl", "bin"));
    const manifest = (version: string) => writeFileSync(join(pkg, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version, target: "x86_64-unknown-linux-musl", variant: "codex", entrypoint: "bin/codex" }));
    manifest(PIN);
    expect(await Effect.runPromise(detectCodex(searched(fake.bin)))).toMatchObject({ version: PIN });
    // The codex was replaced by hand with another release: the host beside it may not match.
    manifest("0.166.0");
    invalidateCodexDetection();
    const e = await failure(detectCodex(searched(fake.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: join(fake.dir, HOST), version: PIN, reported: "0.166.0" } });
    expect(e.message).toContain("came with Codex 0.166.0");
    expect(e.fix).toContain("npm install -g @openai/codex@latest");
    // No account read, so no session either; the line shows the version, unsupported.
    expect(await Effect.runPromise(codexProviderInfo(searched(fake.bin)))).toMatchObject({ detected: true, version: PIN, supported: false, problem: { code: "PROVIDER_UNAVAILABLE" } });
    // No manifest, or one that does not parse: presence only.
    writeFileSync(join(pkg, "codex-package.json"), "{");
    invalidateCodexDetection();
    expect(await Effect.runPromise(detectCodex(searched(fake.bin)))).toMatchObject({ version: PIN });
    expect(() => checkCodeModeHostVersion("/a/bin/codex", "1.0.0", { platform: "linux", readPackage: () => undefined })).not.toThrow();
    // Only a `bin/` folder's parent is the package.
    expect(() => checkCodeModeHostVersion("/a/codex", "1.0.0", { platform: "linux", readPackage: () => '{"version":"0.1.0"}' })).not.toThrow();
  });

  test.skipIf(NO_FAKE)("a_launch_refuses_another_host_file_than_detection_checked", async () => {
    const fake = installFake("swap");
    const host = located(join(fake.dir, HOST));
    expect(checkHostProbed(host)).toBe(host.real);
    appendFileSync(join(fake.dir, HOST), "swapped");
    expect(() => checkHostProbed(host)).toThrow(expect.objectContaining({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged" } }));
    // Detection that checked none is never a pass.
    expect(() => checkHostProbed(undefined)).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "binaryChanged" }) }));
  });
});

test("the_host_path_and_the_repair_per_install_kind", () => {
  expect(codeModeHostPath("/o/vendor/t/bin/codex", "linux")).toBe("/o/vendor/t/bin/codex-code-mode-host");
  expect(codeModeHostPath("C:\\n\\bin\\codex.exe", "win32")).toBe("C:\\n\\bin\\codex-code-mode-host.exe");
  expect(codexRepair("/h/.local/share/mise/installs/codex/0.167.1/node_modules/.mise/@openai+codex-linux-x64@0.167.1-linux-x64/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toContain("mise install codex@latest");
  expect(codexRepair("/h/.local/share/pnpm/global/5/.pnpm/@openai+codex-linux-x64@0.167.1/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toContain("pnpm add -g @openai/codex@latest");
  expect(codexRepair("/opt/homebrew/Cellar/codex/0.167.1/bin/codex")).toContain("brew upgrade codex");
  expect(codexRepair("/h/.codex/packages/standalone/releases/0.167.0-x/bin/codex")).toContain("Codex's own installer");
  expect(codexRepair("/usr/lib/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toBe("`npm install -g @openai/codex@latest`");
  expect(codexRepair("C:\\Users\\u\\AppData\\Roaming\\npm\\node_modules\\@openai\\codex\\vendor\\x\\bin\\codex.exe")).toBe("`npm install -g @openai/codex@latest`");
  // A test's fake file system: present or not, and the trust seam's answer.
  const isFile = (p: string) => p === "/f/bin/codex-code-mode-host";
  expect(checkCodeModeHost("/f/bin/codex", { platform: "linux", isFile })).toMatchObject({ path: "/f/bin/codex-code-mode-host" });
  expect(() => checkCodeModeHost("/g/bin/codex", { platform: "linux", isFile })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostMissing", at: "/g/bin/codex-code-mode-host" }) }));
});
