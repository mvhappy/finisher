// Codex's code-mode host in the user's own install (#831, owner decision of 2026-11-30; spec 7
// §4.6, `codex/host.ts`): detection refuses a Codex whose host is missing, not a file, beside a
// link instead of its target, untrusted or from another release, with the repair; nothing of the
// Codex runs then. Everything runs `fake-codex` (no real CLI, no sign-in).
import { appendFileSync, chmodSync, copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type CodexDetectDeps, codexProviderInfo, detectCodex, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { checkCodeModeHost, checkCodeModeHostVersion, childCodexHome, codeModeHostName, codeModeHostRefusal, codexLaunchGuard, codexRepair, type HostFs, hostDeniedRefusal, recheckCodeModeHost, resolveCodeModeHost } from "../src/agent/codex/host.ts";
import { under } from "../src/agent/codex/host-resolve.ts";
import { codexInstallRead } from "../src/agent/codex/install.ts";
import { chooseCliHome } from "../src/agent/cli-home-core.ts";
import { fullyQualified } from "../src/agent/platform-path.ts";
import { probeCodex } from "../src/agent/codex/probe.ts";
import { finError } from "../src/errors.ts";
import { type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { providerLine } from "../src/agent/console.ts";
import { openHostSandbox, openSessionSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { resolveFinPath } from "../src/agent/settings.ts";
import { resolveSandboxExecPath } from "../src/sandbox/exec.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";
import { located } from "./support/located.ts";
import { ABSENT_HOME } from "./support/absent-home.ts";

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
  const parent = WIN ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CODEX_HOME: codexHome() } : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: ABSENT_HOME, LANG: "C.UTF-8", CODEX_HOME: codexHome() };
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

  test.skipIf(NO_FAKE || WIN)("a_host_codex_reaches_through_a_link_is_refused: the sandbox grants the file, never the link (Codex review of d13a71c26)", async () => {
    // A source build: `~/codex-build/codex`, its sibling host a link to `helpers/`. Linux's mount
    // namespace hides the home but for the granted files, so Codex's lookup path finds nothing.
    const fake = installFake("codex-build");
    const helpers = join(fake.dir, "helpers");
    mkdirSync(helpers, { mode: 0o755 });
    const target = join(helpers, HOST);
    writeFileSync(target, "", { mode: 0o755 });
    const host = join(fake.dir, HOST);
    unlinkSync(host);
    symlinkSync(target, host);
    const e = await failure(detectCodex(searched(fake.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "codeModeHostLinked", at: host } });
    expect(e.message).toContain(`a link to ${target}`);
    expect(e.fix).toContain(`no link at that name or in a folder on its way (copy ${target} there`);
    // The providers line still shows Codex found, as for every host refusal.
    expect(codeModeHostRefusal(e)).toBe(true);
    // A package whose `codex-resources` folder is a link: the lookup path passes through it.
    const pkgDir = join(tmp, "pkg");
    const fakePkg = installFake(join("pkg", "bin"));
    writeFileSync(join(pkgDir, "codex-package.json"), JSON.stringify({ version: PIN }));
    const store = join(tmp, "store");
    mkdirSync(store, { mode: 0o755 });
    writeFileSync(join(store, HOST), "", { mode: 0o755 });
    symlinkSync(store, join(pkgDir, "codex-resources"));
    const checked = checkCodeModeHost(realpathSync(fakePkg.bin), { platform: process.platform });
    expect(checked).toMatchObject({ path: join(pkgDir, "codex-resources", HOST), real: join(store, HOST), linked: true });
    // Its file itself there: no refusal.
    unlinkSync(join(pkgDir, "codex-resources"));
    mkdirSync(join(pkgDir, "codex-resources"), { mode: 0o755 });
    writeFileSync(join(pkgDir, "codex-resources", HOST), "", { mode: 0o755 });
    const own = checkCodeModeHost(realpathSync(fakePkg.bin), { platform: process.platform });
    expect(own.linked).toBeUndefined();
    expect(() => checkCodeModeHostVersion(own, PIN)).not.toThrow();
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
    // A manifest that does not parse names no release: a mismatch, never a pass (review of fb9170507).
    writeFileSync(join(pkg, "codex-package.json"), "{");
    invalidateCodexDetection();
    expect(await failure(detectCodex(searched(fake.bin)))).toMatchObject({ details: { reason: "codeModeHostMismatch", version: PIN } });
    const h = { path: "/a/bin/codex-code-mode-host", codex: "/a/bin/codex", manifest: "/a/codex-package.json" };
    expect(() => checkCodeModeHostVersion({ ...h, manifestVersion: "1.0.0" }, "1.0.0")).not.toThrow();
    // Not in a package: no manifest, presence only.
    expect(() => checkCodeModeHostVersion({ path: "/a/codex-code-mode-host", codex: "/a/codex", manifestVersion: "0.1.0" }, "1.0.0")).not.toThrow();
    // The semver core decides: build metadata and a prerelease tag are not another release.
    for (const v of ["1.0.0+vendor", "1.0.0", "1.0.0-rc.1"]) expect(() => checkCodeModeHostVersion({ ...h, manifestVersion: v }, "1.0.0"), v).not.toThrow();
    expect(() => checkCodeModeHostVersion({ ...h, manifestVersion: "1.0.1" }, "1.0.0+build.7")).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostMismatch" }) }));
  });

  test.skipIf(NO_FAKE || WIN)("a_host_linked_into_another_install_is_a_mismatch_whatever_its_release (Codex reviews of 2e9457965, fb9170507)", async () => {
    // Install A (this release) and install B (another), each a package with its manifest; A's host is a link to B's.
    const pkg = (name: string, version: string) => {
      const dir = join(tmp, name, "pkg");
      mkdirSync(join(dir, "bin"), { recursive: true, mode: 0o755 });
      writeFileSync(join(dir, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version }));
      return dir;
    };
    const a = pkg("a", PIN);
    const b = pkg("b", "0.166.0");
    const fake = installFake(join("a", "pkg", "bin"));
    const hostA = join(a, "bin", HOST);
    const hostB = join(b, "bin", HOST);
    writeFileSync(hostB, "", { mode: 0o755 });
    unlinkSync(hostA);
    symlinkSync(hostB, hostA);
    // The trust check accepts the chain and the identity is B's file: another package than the codex's.
    const e = await failure(detectCodex(searched(fake.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: hostA, version: PIN } });
    expect(e.message).toContain(hostB);
    expect(e.message).toContain("another Codex package");
    // B of the same release: still another package, refused (a cross-package link).
    writeFileSync(join(b, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN }));
    invalidateCodexDetection();
    expect(await failure(detectCodex(searched(fake.bin)))).toMatchObject({ details: { reason: "codeModeHostMismatch", at: hostA } });
    // A host linked out of A's package to a file of no package: no release to vouch for it.
    const loose = join(tmp, "loose");
    mkdirSync(loose, { mode: 0o755 });
    writeFileSync(join(loose, HOST), "", { mode: 0o755 });
    unlinkSync(hostA);
    symlinkSync(join(loose, HOST), hostA);
    invalidateCodexDetection();
    const outside = await failure(detectCodex(searched(fake.bin)));
    expect(outside).toMatchObject({ details: { reason: "codeModeHostMismatch", at: hostA } });
    expect(outside.message).toContain("no Codex package");
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_rechecks_the_lookup_path: a repointed link, another file, a new host Codex would prefer", async () => {
    const fake = installFake("recheck");
    const real = realpathSync(fake.bin);
    const host = join(fake.dir, HOST);
    // The host is a link to a file in the same trusted install.
    const v1 = join(fake.dir, "host-v1");
    unlinkSync(host);
    writeFileSync(v1, "v1", { mode: 0o755 });
    symlinkSync(v1, host);
    const checked = checkCodeModeHost(real, { platform: process.platform });
    expect(checked).toMatchObject({ path: host, real: v1, trusted: true });
    expect(recheckCodeModeHost(checked, process.platform)).toBe(v1);
    // Repointed while the old target stays: the target's own identity is unchanged, the lookup path is not.
    const v2 = join(fake.dir, "host-v2");
    writeFileSync(v2, "v2", { mode: 0o755 });
    unlinkSync(host);
    symlinkSync(v2, host);
    const e = (() => {
      try {
        recheckCodeModeHost(checked, process.platform);
      } catch (x) {
        return x as FinError;
      }
      return undefined;
    })();
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "binaryChanged", at: host } });
    expect(e?.message).toContain(`it now leads to ${v2}`);
    expect(e?.fix).toContain("update or repair your Codex install");
    // The same file changed in place.
    unlinkSync(host);
    symlinkSync(v1, host);
    appendFileSync(v1, "swapped");
    expect(() => recheckCodeModeHost(checked, process.platform)).toThrow(expect.objectContaining({ message: expect.stringContaining("another file now") }));
    // Detection that checked none is never a pass.
    expect(() => recheckCodeModeHost(undefined, process.platform)).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "binaryChanged" }) }));
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_refuses_when_codex_would_now_start_another_host (a package's codex-resources)", async () => {
    const pkg = join(tmp, "pkg");
    const fake = installFake(join("pkg", "bin"));
    writeFileSync(join(pkg, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN }));
    const checked = checkCodeModeHost(realpathSync(fake.bin), { platform: process.platform });
    expect(checked.path).toBe(join(fake.dir, HOST));
    mkdirSync(join(pkg, "codex-resources"));
    writeFileSync(join(pkg, "codex-resources", HOST), "", { mode: 0o755 });
    expect(() => recheckCodeModeHost(checked, process.platform)).toThrow(expect.objectContaining({ message: expect.stringContaining("Codex would now start another file") }));
  });

  test.skipIf(NO_FAKE || WIN)("the_probe_and_the_session_get_the_guard: the host's grant and the last checks before the exec", async () => {
    const fake = installFake("guard");
    const real = realpathSync(fake.bin);
    const host = checkCodeModeHost(real, { platform: process.platform, dev: true });
    // A session is granted the host it starts; the probe never starts one and is granted none.
    expect(codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: true }).extraRead).toEqual([join(dirname(real), HOST)]);
    const guard = codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: false });
    expect(guard.extraRead).toEqual([]);
    // Not a standalone install: any child's home resolves the same host.
    for (const d of ["throwaway", "codex-home"]) mkdirSync(join(tmp, d, ".codex"), { recursive: true });
    expect(() => guard.beforeExec({ CODEX_HOME: join(tmp, "throwaway", ".codex") })).not.toThrow();
    expect(() => guard.beforeExec({ CODEX_HOME: join(tmp, "codex-home", ".codex") })).not.toThrow();
    // No CODEX_HOME (Finisher always sets one) is never guessed from HOME.
    expect(() => guard.beforeExec({ HOME: join(tmp, "throwaway") })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostHome" }), message: expect.stringContaining("without CODEX_HOME") }));
    // The probe runs it as its spawn's last step: a host changed by then stops the probe before Codex runs.
    appendFileSync(join(fake.dir, HOST), "swapped");
    const exit = await Effect.runPromiseExit(probeCodex({ sandbox: sandboxDeps(), binary: real, timeoutMs: 15_000, mode: "auto", guard }));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(JSON.stringify(exit)).toContain("binaryChanged");
    expect(existsSync(fake.observed)).toBe(false);
  });
});

test("the_repair_per_install_kind", () => {
  expect(codexRepair("/h/.local/share/mise/installs/codex/0.167.1/node_modules/.mise/@openai+codex-linux-x64@0.167.1-linux-x64/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toContain("mise install codex@latest");
  expect(codexRepair("/h/.local/share/pnpm/global/5/.pnpm/@openai+codex-linux-x64@0.167.1/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toContain("pnpm add -g @openai/codex@latest");
  expect(codexRepair("/opt/homebrew/Cellar/codex/0.167.1/bin/codex")).toContain("brew upgrade codex");
  expect(codexRepair("/h/.codex/packages/standalone/releases/0.167.0-x/bin/codex")).toContain("Codex's own installer");
  expect(codexRepair("/usr/lib/node_modules/@openai/codex-linux-x64/vendor/x/bin/codex")).toBe("`npm install -g @openai/codex@latest`");
  expect(codexRepair("C:\\Users\\u\\AppData\\Local\\Microsoft\\WinGet\\Packages\\OpenAI.Codex_Microsoft.Winget.Source_8wekyb3d8bbwe\\Codex-x86_64-pc-windows-msvc.exe")).toContain("winget upgrade OpenAI.Codex");
  expect(codexRepair("C:\\Users\\u\\AppData\\Roaming\\npm\\node_modules\\@openai\\codex\\vendor\\x\\bin\\codex.exe")).toBe("`npm install -g @openai/codex@latest`");
  // A test's fake file system: present or not, and the trust seam's answer.
  const isFile = (p: string) => p === "/f/bin/codex-code-mode-host";
  expect(checkCodeModeHost("/f/bin/codex", { platform: "linux", isFile })).toMatchObject({ path: "/f/bin/codex-code-mode-host" });
  expect(() => checkCodeModeHost("/g/bin/codex", { platform: "linux", isFile })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostMissing", at: "/g/bin/codex-code-mode-host" }) }));
});

/** A fake file system: files (with their text) and folders; `realpath` is the identity. */
function fakeFs(files: Record<string, string>, dirs: readonly string[]): HostFs {
  return { isFile: (p) => Object.hasOwn(files, p), isDir: (p) => dirs.includes(p), read: (p) => files[p], realpath: (p) => (Object.hasOwn(files, p) || dirs.includes(p) ? p : undefined), exists: (p) => Object.hasOwn(files, p) || dirs.includes(p) };
}

describe("which host Codex 0.167 starts (its install-context resolver, every layout)", () => {
  const H = "codex-code-mode-host";
  const M = '{"layoutVersion":1,"version":"0.167.0"}';
  test("a package: codex-resources first, then bin; no manifest is no package", () => {
    const both = fakeFs({ "/p/bin/codex": "", "/p/codex-package.json": M, [`/p/codex-resources/${H}`]: "", [`/p/bin/${H}`]: "" }, ["/p/bin", "/p/codex-resources", "/p"]);
    expect(resolveCodeModeHost("/p/bin/codex", "linux", undefined, both)).toMatchObject({ path: `/p/codex-resources/${H}`, found: true, layout: { packageDir: "/p", binDir: "/p/bin" } });
    const bin = fakeFs({ "/p/bin/codex": "", "/p/codex-package.json": M, [`/p/bin/${H}`]: "" }, ["/p/bin", "/p"]);
    expect(resolveCodeModeHost("/p/bin/codex", "linux", undefined, bin)).toMatchObject({ path: `/p/bin/${H}`, found: true });
    // No manifest: no layout, so `codex-resources` is not looked at; the binary's folder is.
    const bare = fakeFs({ "/p/bin/codex": "", [`/p/codex-resources/${H}`]: "" }, ["/p/bin", "/p/codex-resources", "/p"]);
    expect(resolveCodeModeHost("/p/bin/codex", "linux", undefined, bare)).toEqual({ path: `/p/bin/${H}`, found: false, manifests: [{ at: "/p/codex-package.json", verdict: "absent" }] });
  });

  test("a binary in codex-resources: the package's bin beside it", () => {
    const fs = fakeFs({ "/p/codex-resources/codex": "", "/p/codex-package.json": M, [`/p/bin/${H}`]: "" }, ["/p/bin", "/p/codex-resources", "/p"]);
    expect(resolveCodeModeHost("/p/codex-resources/codex", "linux", undefined, fs)).toMatchObject({ path: `/p/bin/${H}`, found: true, layout: { binDir: "/p/bin" } });
  });

  test("macOS's provisioned CodexCLI.app: the outer package's bin, not beside the binary", () => {
    const exe = "/o/CodexCLI.app/Contents/MacOS/codex";
    const fs = fakeFs({ [exe]: "", "/o/codex-package.json": M, [`/o/bin/${H}`]: "", [`/o/CodexCLI.app/Contents/MacOS/${H}`]: "" }, ["/o/bin", "/o"]);
    expect(resolveCodeModeHost(exe, "darwin", undefined, fs)).toMatchObject({ path: `/o/bin/${H}`, found: true });
    // The package's bin holds none: Codex's last answer is the binary's sibling, which it starts when it is there.
    const inBundle = fakeFs({ [exe]: "", "/o/codex-package.json": M, [`/o/CodexCLI.app/Contents/MacOS/${H}`]: "" }, ["/o/bin", "/o"]);
    expect(resolveCodeModeHost(exe, "darwin", undefined, inBundle)).toEqual({ path: `/o/CodexCLI.app/Contents/MacOS/${H}`, found: true, layout: { packageDir: "/o", binDir: "/o/bin" }, manifests: [{ at: "/o/codex-package.json", verdict: "accepted" }] });
    expect(resolveCodeModeHost(exe, "darwin", undefined, fakeFs({ [exe]: "", "/o/codex-package.json": M }, ["/o/bin", "/o"]))).toMatchObject({ path: `/o/CodexCLI.app/Contents/MacOS/${H}`, found: false });
    // Another bundle name is no layout: beside the binary.
    const other = "/o/Other.app/Contents/MacOS/codex";
    expect(resolveCodeModeHost(other, "darwin", undefined, fakeFs({ [other]: "", "/o/codex-package.json": M, [`/o/bin/${H}`]: "" }, ["/o/bin", "/o", "/o/Other.app/Contents/MacOS"]))).toEqual({ path: `/o/Other.app/Contents/MacOS/${H}`, found: false, manifests: [] });
  });

  test("WinGet: the package root names this executable as its entrypoint (Windows only)", () => {
    const exe = "C:\\w\\codex-x86_64-pc-windows-msvc.exe";
    const win = (entrypoint: string) => fakeFs({ [exe]: "", "C:\\w\\codex-package.json": JSON.stringify({ layoutVersion: 1, entrypoint }), [`C:\\w\\codex-resources\\${H}.exe`]: "", [`C:\\w\\${H}.exe`]: "" }, ["C:\\w", "C:\\w\\codex-resources"]);
    expect(resolveCodeModeHost(exe, "win32", undefined, win("codex-x86_64-pc-windows-msvc.exe"))).toMatchObject({ path: `C:\\w\\codex-resources\\${H}.exe`, layout: { packageDir: "C:\\w" } });
    // Another entrypoint: not this package; the binary's folder.
    const r = resolveCodeModeHost(exe, "win32", undefined, win("codex.exe"));
    expect(r).toEqual({ path: `C:\\w\\${H}.exe`, found: true, manifests: [{ at: "C:\\w\\codex-package.json", verdict: "rejected" }] });
    // Elsewhere the root manifest is not read.
    const posixExe = "/w/codex";
    expect(resolveCodeModeHost(posixExe, "linux", undefined, fakeFs({ [posixExe]: "", "/w/codex-package.json": JSON.stringify({ layoutVersion: 1, entrypoint: "codex" }), [`/w/codex-resources/${H}`]: "" }, ["/w", "/w/codex-resources"]))).toEqual({ path: `/w/${H}`, found: false, manifests: [] });
  });

  test("a legacy standalone release under CODEX_HOME: its codex-resources first, only for that home", () => {
    const rel = "/h/.codex/packages/standalone/releases/0.167.0-x86_64-unknown-linux-musl";
    const fs = fakeFs({ [`${rel}/codex`]: "", [`${rel}/codex-resources/${H}`]: "", [`${rel}/${H}`]: "" }, ["/h/.codex", rel, `${rel}/codex-resources`]);
    expect(resolveCodeModeHost(`${rel}/codex`, "linux", "/h/.codex", fs)).toEqual({ path: `${rel}/codex-resources/${H}`, found: true, manifests: [] });
    // Another home (or none): not a standalone install, so beside the binary.
    expect(resolveCodeModeHost(`${rel}/codex`, "linux", "/other", fakeFs({ [`${rel}/codex`]: "", [`${rel}/codex-resources/${H}`]: "", [`${rel}/${H}`]: "" }, ["/other", rel, `${rel}/codex-resources`]))).toEqual({ path: `${rel}/${H}`, found: true, manifests: [] });
    expect(resolveCodeModeHost(`${rel}/codex`, "linux", undefined, fs)).toEqual({ path: `${rel}/${H}`, found: true, manifests: [] });
  });

  test.skipIf(NO_FAKE || WIN)("detection checks the host Codex picks: a package's codex-resources over bin, end to end", async () => {
    const pkg = join(tmp, "npm", "vendor", "x86_64-unknown-linux-musl");
    const fake = installFake(join("npm", "vendor", "x86_64-unknown-linux-musl", "bin"));
    writeFileSync(join(pkg, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN }));
    mkdirSync(join(pkg, "codex-resources"));
    const preferred = join(pkg, "codex-resources", HOST);
    writeFileSync(preferred, "", { mode: 0o755 });
    expect(await Effect.runPromise(detectCodex(searched(fake.bin)))).toMatchObject({ host: { path: preferred, trusted: true } });
    // The preferred one untrusted: refused, though a good one sits in bin (Codex would not start that one).
    chmodSync(preferred, 0o777);
    invalidateCodexDetection();
    expect(await failure(detectCodex(searched(fake.bin)))).toMatchObject({ details: { reason: "codeModeHostUntrusted", at: preferred } });
  });
});

test("standalone_containment_is_by_component_and_case_as_written", () => {
  expect(under("/h/.codex/packages/standalone/releases/..release", "/h/.codex/packages/standalone/releases", "linux")).toBe(true);
  expect(under("/h/.codex/packages/standalone/releases", "/h/.codex/packages/standalone/releases", "linux")).toBe(true);
  expect(under("/h/.codex/packages/standalone/releasesX/r", "/h/.codex/packages/standalone/releases", "linux")).toBe(false);
  expect(under("/h/.codex/packages/standalone", "/h/.codex/packages/standalone/releases", "linux")).toBe(false);
  expect(under("C:\\U\\.codex\\packages\\standalone\\releases\\r", "C:\\U\\.codex\\packages\\standalone\\releases", "win32")).toBe(true);
  // Upstream compares canonical components as written: another case is another path.
  expect(under("C:\\U\\.CODEX\\packages\\standalone\\releases\\r", "C:\\U\\.codex\\packages\\standalone\\releases", "win32")).toBe(false);
  const rel = "/h/.codex/packages/standalone/releases/..0.167.0";
  const H = "codex-code-mode-host";
  expect(resolveCodeModeHost(`${rel}/codex`, "linux", "/h/.codex", fakeFs({ [`${rel}/codex`]: "", [`${rel}/codex-resources/${H}`]: "", [`${rel}/${H}`]: "" }, ["/h/.codex", rel, `${rel}/codex-resources`]))).toMatchObject({ path: `${rel}/codex-resources/${H}` });
});

describe("the host is resolved with the Codex home of the process about to start (#831, second review)", () => {
  test("the_child's_codex_home: only CODEX_HOME, as Codex reads it, never a fallback (#831, third review)", () => {
    const fs = fakeFs({}, ["/c", "C:\\c"]);
    expect(childCodexHome({ CODEX_HOME: "/c", HOME: "/h" }, "linux", fs)).toEqual({ home: "/c" });
    // Never a fallback: unset or empty is Finisher's bug, whatever HOME or USERPROFILE say.
    for (const env of [{ CODEX_HOME: "", HOME: "/h" }, { HOME: "/h" }, {}]) expect(childCodexHome(env, "linux", fs)).toMatchObject({ problem: expect.stringContaining("without CODEX_HOME") });
    expect(childCodexHome({ USERPROFILE: "C:\\U" }, "win32", fs)).toMatchObject({ problem: expect.stringContaining("without CODEX_HOME") });
    // As Codex reads one: no `~` expansion (relative), an existing folder.
    expect(childCodexHome({ CODEX_HOME: "~/.codex" }, "linux", fs)).toMatchObject({ problem: expect.stringContaining("not a fully qualified path") });
    // A realpath that fails is refused, never read as the raw path (Codex 0.167 errors there too).
    expect(childCodexHome({ CODEX_HOME: "/missing" }, "linux", fs)).toMatchObject({ problem: expect.stringContaining("cannot be resolved") });
    const unresolvable: HostFs = { ...fs, isDir: () => true, realpath: () => undefined };
    expect(childCodexHome({ CODEX_HOME: "/c" }, "linux", unresolvable)).toMatchObject({ problem: expect.stringContaining("cannot be resolved") });
  });

  test("windows: CODEX_HOME must be fully qualified (a drive and a separator, or UNC), and resolve (#831, fourth review)", () => {
    const fs = fakeFs({}, ["C:\\x", "\\\\srv\\share\\h", "\\codex-home", "C:codex"]);
    expect(childCodexHome({ CODEX_HOME: "C:\\x" }, "win32", fs)).toEqual({ home: "C:\\x" });
    expect(childCodexHome({ CODEX_HOME: "\\\\srv\\share\\h" }, "win32", fs)).toEqual({ home: "\\\\srv\\share\\h" });
    // `\codex-home` is the current drive's root (win32.isAbsolute takes it), `C:codex` the drive's current folder.
    for (const p of ["\\codex-home", "C:codex"]) expect(childCodexHome({ CODEX_HOME: p }, "win32", fs), p).toMatchObject({ problem: expect.stringContaining("not a fully qualified path") });
    expect(childCodexHome({ CODEX_HOME: "C:\\x" }, "win32", { ...fs, realpath: () => undefined })).toMatchObject({ problem: expect.stringContaining("cannot be resolved") });
    // Where Finisher chooses the home it passes: the same rule.
    expect(() => chooseCliHome("codex", "win32", { CODEX_HOME: "\\codex-home" })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "relativeHome" }) }));
    expect(chooseCliHome("codex", "win32", { CODEX_HOME: "C:\\x" })).toMatchObject({ value: "C:\\x" });
    expect(chooseCliHome("codex", "win32", { CODEX_HOME: "\\\\srv\\share\\h" })).toMatchObject({ value: "\\\\srv\\share\\h" });
  });

  test("windows: USERPROFILE does not decide (Codex reads the Profile known folder; Finisher sets CODEX_HOME)", () => {
    const rel = "C:\\U\\.codex\\packages\\standalone\\releases\\0.167.0";
    const H = "codex-code-mode-host.exe";
    const fs = fakeFs({ [`${rel}\\codex.exe`]: "", [`${rel}\\codex-resources\\${H}`]: "", [`${rel}\\${H}`]: "" }, ["C:\\U\\.codex", rel, `${rel}\\codex-resources`]);
    const picked = (env: Record<string, string>) => {
      const h = childCodexHome(env, "win32", fs);
      return "problem" in h ? h.problem : resolveCodeModeHost(`${rel}\\codex.exe`, "win32", h.home, fs).path;
    };
    const home = "C:\\U\\.codex";
    expect(picked({ CODEX_HOME: home, USERPROFILE: "C:\\U" })).toBe(`${rel}\\codex-resources\\${H}`);
    expect(picked({ CODEX_HOME: home, USERPROFILE: "C:\\fin\\agents\\host-x\\tmp\\home" })).toBe(`${rel}\\codex-resources\\${H}`);
    expect(picked({ USERPROFILE: "C:\\U" })).toContain("without CODEX_HOME");
  });

  test.skipIf(NO_FAKE || WIN)("a_legacy_standalone_release: the session on its home passes; another home, and the probe's throwaway one, are refused", async () => {
    const home = join(tmp, "home", ".codex");
    const rel = join(home, "packages", "standalone", "releases", "0.167.0-x86_64-unknown-linux-musl");
    const fake = installFake(join("home", ".codex", "packages", "standalone", "releases", "0.167.0-x86_64-unknown-linux-musl"));
    mkdirSync(join(rel, "codex-resources"));
    writeFileSync(join(rel, "codex-resources", HOST), "", { mode: 0o755 });
    const real = realpathSync(fake.bin);
    const host = checkCodeModeHost(real, { platform: process.platform, codexHome: home, dev: true });
    expect(host.path).toBe(join(rel, "codex-resources", HOST));
    const session = codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: true });
    expect(() => session.beforeExec({ CODEX_HOME: home })).not.toThrow();
    expect(() => session.beforeExec({ HOME: join(tmp, "home") })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostHome" }) }));
    mkdirSync(join(tmp, "elsewhere"));
    const other = (() => {
      try {
        session.beforeExec({ CODEX_HOME: join(tmp, "elsewhere") });
      } catch (e) {
        return e as FinError;
      }
      return undefined;
    })();
    expect(other).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostHome", at: join(rel, HOST) } });
    expect(other?.message).toContain(`not ${join(rel, "codex-resources", HOST)}`);
    expect(other?.fix).toContain("reinstall Codex");
    // The probe runs on a throwaway home: its Codex would start the sibling, so it is refused before Codex runs.
    const probe = codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: false });
    const exit = await Effect.runPromiseExit(probeCodex({ sandbox: sandboxDeps(), binary: real, timeoutMs: 15_000, mode: "auto", guard: probe }));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(JSON.stringify(exit)).toContain("codeModeHostHome");
    expect(existsSync(fake.observed)).toBe(false);
  });

  test.skipIf(NO_FAKE || WIN)("a_package_install: the probe on its throwaway home runs (the same host whatever the home)", async () => {
    const pkg = join(tmp, "npm", "vendor", "x86_64-unknown-linux-musl");
    const fake = installFake(join("npm", "vendor", "x86_64-unknown-linux-musl", "bin"));
    writeFileSync(join(pkg, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN }));
    const real = realpathSync(fake.bin);
    const host = checkCodeModeHost(real, { platform: process.platform, codexHome: join(tmp, "codex-home"), dev: true });
    const r = await Effect.runPromise(probeCodex({ sandbox: sandboxDeps(), binary: real, timeoutMs: 15_000, mode: "auto", guard: codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: false }) }));
    expect(r.version).toBe(PIN);
  });
});

const CONFINED = process.platform === "linux" && sandboxStatus().agent.kind === "enforced" && existsSync(resolveSandboxExecPath());
const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);

describe("a host under a path the agent profile denies, confined (#831, second review)", () => {
  /** The install beside `<tmp>/cli`, its host a link into `denied` under the user's home `<tmp>/home`. */
  function hostIn(denied: string) {
    const fake = installFake("cli");
    const dir = join(tmp, "home", denied);
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    const target = join(dir, HOST);
    writeFileSync(target, "", { mode: 0o755 });
    unlinkSync(join(fake.dir, HOST));
    symlinkSync(target, join(fake.dir, HOST));
    const real = realpathSync(fake.bin);
    return { fake, real, host: checkCodeModeHost(real, { platform: process.platform, dev: true }) };
  }

  // The host lies in `~/.ssh`, which the agent profile denies in every mode (`~/.codex` is denied
  // only where the process runs on another home, and #874 opens one file of it for the program).
  test.skipIf(NO_FAKE || !CONFINED)("the_probe_under_the_launcher_runs: it is granted no host, so a denied path is never a grant", async () => {
    const { fake, real, host } = hostIn(".ssh");
    expect(host.real).toBe(join(tmp, "home", ".ssh", HOST));
    const { status: _s, ...launched } = { ...sandboxDeps(), parent: { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8" }, agentListener: async () => "tcp:127.0.0.1:1" };
    // As a test-hooks build runs a fake: `FIN_CODEX_BIN` grants its folder (its sidecar), never the host's link target.
    const was = process.env.FIN_CODEX_BIN;
    process.env.FIN_CODEX_BIN = fake.bin;
    try {
      const r = await Effect.runPromise(probeCodex({ sandbox: launched, binary: real, timeoutMs: 30_000, mode: "auto", guard: codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: false }) }));
      expect(r.version).toBe(PIN);
      // With the host granted (as a session is), the probe's profile refuses it: what the probe no longer asks.
      mkdirSync(join(tmp, "data2"), { mode: 0o700 });
      const granted = await Effect.runPromiseExit(probeCodex({ sandbox: { ...launched, serverData: join(tmp, "data2") }, binary: real, timeoutMs: 30_000, mode: "auto", guard: codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: true }) }));
      expect(JSON.stringify(granted)).toContain("is inside the denied path");
    } finally {
      if (was === undefined) delete process.env.FIN_CODEX_BIN;
      else process.env.FIN_CODEX_BIN = was;
    }
  }, 60_000);

  test.skipIf(NO_FAKE || !CONFINED)("a_session's_host_in_a_denied_path_is_refused_as_such", async () => {
    const { fake, host } = hostIn(".ssh");
    const data = join(tmp, "sdata");
    const project = join(tmp, "P");
    for (const d of [data, project]) mkdirSync(d, { recursive: true, mode: 0o700 });
    const session = { id: "01S0000000000000000000000B", projectId: "01P0000000000000000000000B", harness: "codex", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(
        Scope.provide(scope)(openSessionSandbox(session, "codex", { serverData: data, projectDirOf: () => project, finPath: FIN, localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:9", parent: { ...process.env, HOME: join(tmp, "home"), PATH: "/usr/bin:/bin" }, loginPath: async () => "/usr/bin:/bin", killGraceMs: 2000 })),
      );
      expect(box.mode).toBe("launcher");
      // What the adapter's spawn does: the session's grants, the profile's answer mapped to the host's refusal.
      const guard = codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: true });
      const exit = await Effect.runPromiseExit(box.spawn(["/bin/true"], { cwd: box.workspace, stdio: "pipe", extraRead: [...guard.extraRead], beforeExec: guard.beforeExec }).pipe(Effect.mapError((e) => hostDeniedRefusal(e, host))));
      expect(Exit.isFailure(exit)).toBe(true);
      const err = JSON.stringify(exit);
      expect(err).toContain("codeModeHostDenied");
      expect(err).toContain(join(tmp, "home", ".ssh"));
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 60_000);
});

/** The agent profile is enforced under the launcher on this POSIX host (Seatbelt or Landlock). */
const CONFINED_POSIX = (process.platform === "linux" || process.platform === "darwin") && sandboxStatus().agent.kind === "enforced" && existsSync(resolveSandboxExecPath());

describe("a standalone install's host in the denied ~/.codex, confined (#831, #874's one-file hole)", () => {
  // Codex's standalone installer keeps its release, host and package manifest included, in
  // `~/.codex`; a session on another Codex home is denied `~/.codex`, and the host and the
  // manifest Codex's resolver tests are granted with the launched codex, one file each.
  function standalone() {
    const home = join(tmp, "home", ".codex");
    const rel = join(home, "packages", "standalone", "releases", `${PIN}-aarch64-apple-darwin`);
    mkdirSync(join(rel, "bin"), { recursive: true, mode: 0o755 });
    mkdirSync(join(rel, "codex-resources"), { mode: 0o755 });
    // The release's own codex: `fake-codex`, which runs Codex 0.167's resolver where it runs.
    const bin = join(rel, "bin", "codex");
    copyFileSync(FAKE_CODEX, bin);
    chmodSync(bin, 0o755);
    writeFileSync(join(rel, "codex-resources", HOST), "", { mode: 0o755 });
    writeFileSync(join(rel, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN, entrypoint: "bin/codex" }));
    writeFileSync(join(home, "auth.json"), "{}", { mode: 0o600 });
    return { home, rel, bin, auth: join(home, "auth.json") };
  }

  test.skipIf(NO_FAKE || !CONFINED_POSIX)("a_session's_codex_starts_the_checked_host_and_reads_nothing_else_of_~/.codex (Codex review of 2e9457965)", async () => {
    const { rel, bin, auth } = standalone();
    mkdirSync(codexHome(), { recursive: true, mode: 0o700 });
    const host = checkCodeModeHost(bin, { platform: process.platform, codexHome: codexHome(), dev: true });
    expect(host.real).toBe(join(rel, "codex-resources", HOST));
    const data = join(tmp, "sdata");
    const project = join(tmp, "P");
    for (const d of [data, project]) mkdirSync(d, { recursive: true, mode: 0o700 });
    const session = { id: "01S0000000000000000000000C", projectId: "01P0000000000000000000000C", harness: "codex", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(
        Scope.provide(scope)(
          openSessionSandbox(session, "codex", { serverData: data, projectDirOf: () => project, finPath: FIN, localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:9", parent: { ...process.env, HOME: join(tmp, "home"), PATH: "/usr/bin:/bin", CODEX_HOME: codexHome() }, loginPath: async () => "/usr/bin:/bin", killGraceMs: 2000 }),
        ),
      );
      expect(box.mode).toBe("launcher");
      const guard = codexLaunchGuard({ ...located(bin), host }, process.platform, { starts: true });
      // As the adapter spawns the session's codex: its install, the guard's grants, its Codex home, the last checks.
      const spawn = (argv: string[], install: readonly string[]) =>
        Effect.runPromiseExit(
          box
            .spawn(argv, { cwd: box.workspace, stdio: "pipe", extraRead: [...install, ...guard.extraRead], ...(guard.helper === undefined ? {} : { helper: guard.helper }), ...(guard.packageManifest === undefined ? {} : { packageManifest: guard.packageManifest }), cliHome: true, codexHome: "chosen", beforeExec: guard.beforeExec })
            .pipe(Effect.mapError((e) => hostDeniedRefusal(e, host))),
        );
      const exit = await spawn([bin, "fake-code-mode-host", "--read", auth, "--read", host.real], codexInstallRead(bin, process.platform));
      if (!Exit.isSuccess(exit)) throw new Error(`refused: ${JSON.stringify(exit)}`);
      const c = exit.value;
      c.stdin.end();
      let text = "";
      c.stdout.on("data", (b: Buffer) => (text += b.toString()));
      expect((await c.exited).code).toBe(0);
      // From inside, Codex's resolver finds the package and starts the host Finisher checked; `auth.json` stays denied.
      expect(JSON.parse(text)).toEqual({ host: host.real, found: true, read: { [auth]: false, [host.real]: true } });
      expect(guard.packageManifest).toBe(join(rel, "codex-package.json"));
      // Another program with that host as its helper: no hole, the host's refusal.
      const cat = await spawn(["/bin/cat", host.real], []);
      expect(Exit.isFailure(cat)).toBe(true);
      expect(JSON.stringify(cat)).toContain("codeModeHostDenied");
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 60_000);
});

describe("every Codex process Finisher starts carries CODEX_HOME (#831, third review)", () => {
  test.skipIf(NO_FAKE || WIN)("the_probe: its throwaway home's .codex, made", async () => {
    const fake = installFake("probe-env");
    const real = realpathSync(fake.bin);
    const host = checkCodeModeHost(real, { platform: process.platform, dev: true });
    const inner = codexLaunchGuard({ ...located(fake.bin), host }, process.platform, { starts: false });
    const seen: Readonly<Record<string, string | undefined>>[] = [];
    const made: boolean[] = [];
    const guard = { ...inner, beforeExec: (env: Readonly<Record<string, string | undefined>>) => (seen.push(env), made.push(existsSync(env.CODEX_HOME ?? "")), inner.beforeExec(env)) };
    const r = await Effect.runPromise(probeCodex({ sandbox: sandboxDeps(), binary: real, timeoutMs: 15_000, mode: "auto", guard }));
    expect(r.version).toBe(PIN);
    expect(seen).toHaveLength(1);
    const env = seen[0]!;
    expect(env.CODEX_HOME).toBe(join(env.HOME!, ".codex"));
    expect(env.HOME).toMatch(/[/\\]tmp[/\\]home$/);
    // Made before the exec (the sandbox is gone once the probe returns).
    expect(made).toEqual([true]);
  });

  test.skipIf(WIN)("a_session's_cli_process: the chosen home (the default ~/.codex included); a host sandbox's other processes none", async () => {
    const data = join(tmp, "sdata");
    const project = join(tmp, "P");
    const home = join(tmp, "uhome");
    for (const d of [data, project, join(home, ".codex")]) mkdirSync(d, { recursive: true, mode: 0o700 });
    const session = { id: "01S0000000000000000000000C", projectId: "01P0000000000000000000000C", harness: "codex", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const deps: SessionSandboxDeps = { ...sandboxDeps(), serverData: data, projectDirOf: () => project, parent: { PATH: "/usr/bin:/bin", HOME: home, LANG: "C.UTF-8" } };
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(session, "codex", deps)));
      const run = async (o: { cliHome?: true; codexHome?: "chosen" }) => {
        const c = await Effect.runPromise(box.spawn(["/bin/sh", "-c", 'printf %s "${CODEX_HOME-unset}"'], { cwd: box.workspace, stdio: "pipe", ...o }));
        c.stdin.end();
        let text = "";
        c.stdout.on("data", (b: Buffer) => (text += b.toString()));
        await c.exited;
        return text;
      };
      // Detection's CLI process (the account read: no turn) keeps Codex's own resolution.
      expect(await run({ cliHome: true })).toBe("unset");
      expect(await run({ cliHome: true, codexHome: "chosen" })).toBe(join(home, ".codex"));
      // The session's own processes (the agent's commands) never get it.
      expect(await run({})).toBe("unset");
      // A session's spawn asking for a host sandbox's own Codex home is refused.
      const bad = await Effect.runPromiseExit(box.spawn(["/bin/true"], { cwd: box.workspace, stdio: "pipe", codexHome: "throwaway" }));
      expect(JSON.stringify(bad)).toContain('"reason":"codexHome"');
      // The chosen home only for the CLI process.
      const notCli = await Effect.runPromiseExit(box.spawn(["/bin/true"], { cwd: box.workspace, stdio: "pipe", codexHome: "chosen" }));
      expect(JSON.stringify(notCli)).toContain('"reason":"codexHome"');
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

describe("detection's Codex processes start no turn, so no host (#831, fourth review)", () => {
  test.skipIf(NO_FAKE)("--version, the schema and the account read: no thread or turn, the code-mode host disabled", async () => {
    const fake = installFake("detect-turnless");
    await Effect.runPromise(detectCodex(deps(fake.bin)));
    const runs = JSON.parse(readFileSync(fake.observed, "utf8")) as { argv: string[]; flags?: { disable?: string[] }; received?: { method: string }[] }[];
    const servers = runs.filter((r) => r.argv.includes("app-server") && !r.argv.includes("generate-json-schema"));
    expect(servers.length).toBeGreaterThan(0);
    for (const r of runs) for (const m of r.received ?? []) expect(["initialize", "initialized", "account/read"], m.method).toContain(m.method);
    for (const r of servers) expect(r.flags?.disable ?? []).toContain("code_mode_host");
  });

  test("detection never takes the turn-capable spawn: no launch guard, no explicit Codex home", () => {
    // The guarded spawn (`codexLaunchGuard`, `codexHome`) is the probe's and the session's alone.
    for (const f of ["detect.ts", "drift.ts"]) {
      const src = readFileSync(join(import.meta.dirname, "../src/agent/codex", f), "utf8");
      expect(src, f).not.toMatch(/codexLaunchGuard|codexHome:\s*"/);
      expect(src, f).not.toMatch(/"thread\/start"|"turn\/start"/);
    }
    for (const f of ["probe.ts", "adapter.ts"]) expect(readFileSync(join(import.meta.dirname, "../src/agent/codex", f), "utf8"), f).toMatch(/codexHome: "(throwaway|chosen)"/);
  });
});

describe("the same canonical CODEX_HOME on both sides (#831, fifth review)", () => {
  test.skipIf(WIN)("the OS realpath, as Codex's canonicalize: `link/..` is the target's parent, `missing/..` fails", () => {
    mkdirSync(join(tmp, "other", "inner"), { recursive: true });
    symlinkSync(join(tmp, "other", "inner"), join(tmp, "link"));
    // As written (`path.join` would fold the `..` itself). Node's JS realpath folds `..`
    // lexically: the link's own parent. The kernel's (and Rust's canonicalize): the target's.
    const viaLink = `${tmp}/link/..`;
    const viaMissing = `${tmp}/missing/..`;
    expect(realpathSync(viaLink)).toBe(tmp);
    expect(realpathSync.native(viaLink)).toBe(join(tmp, "other"));
    expect(childCodexHome({ CODEX_HOME: viaLink }, "linux")).toEqual({ home: join(tmp, "other") });
    expect(realpathSync(viaMissing)).toBe(tmp);
    expect(() => realpathSync.native(viaMissing)).toThrow();
    expect(childCodexHome({ CODEX_HOME: viaMissing }, "linux")).toMatchObject({ problem: expect.stringContaining("cannot be resolved") });
    // The resolver's standalone check canonicalizes the home the same way.
    const rel = join(tmp, "other", "packages", "standalone", "releases", "r");
    mkdirSync(join(rel, "codex-resources"), { recursive: true });
    writeFileSync(join(rel, "codex-resources", HOST), "");
    writeFileSync(join(rel, "codex"), ""); // canonicalized as Codex does: it must exist
    expect(resolveCodeModeHost(join(rel, "codex"), "linux", viaLink)).toMatchObject({ path: join(rel, "codex-resources", HOST), found: true });
    expect(resolveCodeModeHost(join(rel, "codex"), "linux", viaMissing)).toMatchObject({ path: join(rel, HOST), found: false });
  });

  test.skipIf(WIN)("the sandbox passes the canonical path: the session's chosen home through a link, the probe's throwaway one", async () => {
    const data = join(tmp, "cdata");
    const project = join(tmp, "CP");
    const home = join(tmp, "realhome");
    for (const d of [data, project, join(home, ".codex")]) mkdirSync(d, { recursive: true, mode: 0o700 });
    symlinkSync(home, join(tmp, "homelink"));
    const session = { id: "01S0000000000000000000000D", projectId: "01P0000000000000000000000D", harness: "codex", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const deps: SessionSandboxDeps = { ...sandboxDeps(), serverData: data, projectDirOf: () => project, parent: { PATH: "/usr/bin:/bin", HOME: join(tmp, "homelink"), LANG: "C.UTF-8" } };
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(session, "codex", deps)));
      const c = await Effect.runPromise(box.spawn(["/bin/sh", "-c", 'printf %s "$CODEX_HOME"'], { cwd: box.workspace, stdio: "pipe", cliHome: true, codexHome: "chosen" }));
      c.stdin.end();
      let text = "";
      c.stdout.on("data", (b: Buffer) => (text += b.toString()));
      await c.exited;
      expect(text).toBe(join(home, ".codex"));
      // Remote Control's switch passes with `1` only; any other `CODEX_INTERNAL_*` never.
      const env = async (add: Record<string, string>) => JSON.stringify(await Effect.runPromiseExit(box.spawn(["/usr/bin/true"], { cwd: box.workspace, stdio: "pipe", env: add })));
      expect(await env({ CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED: "1" })).toContain('"_tag":"Success"');
      expect(await env({ CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED: "0" })).toContain("SANDBOX_ENV");
      expect(await env({ CODEX_INTERNAL_ORIGINATOR_OVERRIDE: "x" })).toContain("SANDBOX_ENV");
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

describe("a fully qualified Windows path: complete roots only (#831, fifth review)", () => {
  test("accepted: a drive and a separator, a UNC share, a verbatim drive root or verbatim UNC share", () => {
    for (const p of ["C:\\x", "C:/x", "C:\\", "\\\\srv\\share", "\\\\srv\\share\\h", "//srv/share/h", "\\\\?\\C:\\x", "\\\\?\\UNC\\srv\\share\\h", "\\\\?\\unc\\srv\\share"]) expect(fullyQualified(p, "win32"), p).toBe(true);
  });
  test("refused: drive-relative, a server without a share, a verbatim drive without its root, any device path", () => {
    for (const p of ["\\codex-home", "C:codex", "codex", "\\\\srv", "\\\\srv\\", "\\\\?\\C:", "\\\\?\\C:x", "\\\\?\\UNC\\srv", "\\\\?\\UNC\\srv\\", "\\\\.\\", "\\\\.\\C:\\x", "\\\\.\\pipe\\x", "\\\\?\\"]) expect(fullyQualified(p, "win32"), p).toBe(false);
    // And the guard and the chooser refuse them alike.
    expect(childCodexHome({ CODEX_HOME: "\\\\srv" }, "win32", fakeFs({}, ["\\\\srv"]))).toMatchObject({ problem: expect.stringContaining("not a fully qualified path") });
    expect(() => chooseCliHome("codex", "win32", { CODEX_HOME: "\\\\.\\C:\\x" })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "relativeHome" }) }));
  });
  test("elsewhere a leading slash", () => {
    expect(fullyQualified("/h/.codex", "linux")).toBe(true);
    for (const p of ["h/.codex", "~/.codex", ""]) expect(fullyQualified(p, "darwin"), p).toBe(false);
  });
});

describe("detection's processes: Codex's own home, Remote Control off on the account read (#831, fifth review)", () => {
  test.skipIf(NO_FAKE)("the account read's app server carries the switch and the chosen override; --version and the schema get no CODEX_HOME", async () => {
    const fake = installFake("detect-env");
    // finisherd's environment names a Codex home (an override): the account read gets it, as written.
    await Effect.runPromise(detectCodex(deps(fake.bin)));
    const runs = JSON.parse(readFileSync(fake.observed, "utf8")) as { argv: string[]; envNames?: string[] }[];
    const server = runs.find((r) => r.argv.includes("app-server") && !r.argv.includes("generate-json-schema"));
    expect(server?.envNames).toContain("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED");
    expect(server?.envNames).toContain("CODEX_HOME");
    // `--version` and the schema run in the host sandbox with none (Codex resolves its default there).
    for (const r of runs.filter((x) => x !== server)) expect(r.envNames ?? [], r.argv.join(" ")).not.toContain("CODEX_HOME");
  });
});

describe("an explicit CODEX_HOME through a link is passed canonical too (#831, sixth review)", () => {
  /** What `$CODEX_HOME` the spawn's child sees, or the spawn's failure. */
  async function seen(box: SessionSandbox, o: { cliHome: true; codexHome?: "chosen" }): Promise<string> {
    const exit = await Effect.runPromiseExit(box.spawn(["/bin/sh", "-c", 'printf %s "${CODEX_HOME-unset}"'], { cwd: box.workspace, stdio: "pipe", ...o }));
    if (Exit.isFailure(exit)) return JSON.stringify(exit.cause);
    const c = exit.value;
    c.stdin.end();
    let text = "";
    c.stdout.on("data", (b: Buffer) => (text += b.toString()));
    await c.exited;
    return text;
  }

  test.skipIf(WIN)("the session's app server and detection's account read get the link's target; one that does not resolve is refused, named", async () => {
    const real = join(tmp, "Library", "Application Support", "Codex");
    mkdirSync(real, { recursive: true, mode: 0o700 });
    symlinkSync(real, join(tmp, "codex-home-link"));
    const data = join(tmp, "edata");
    const project = join(tmp, "EP");
    for (const d of [data, project, join(tmp, "ehome")]) mkdirSync(d, { recursive: true, mode: 0o700 });
    const parent = (codexHome: string) => ({ PATH: "/usr/bin:/bin", HOME: join(tmp, "ehome"), LANG: "C.UTF-8", CODEX_HOME: codexHome });
    const session = { id: "01S0000000000000000000000E", projectId: "01P0000000000000000000000E", harness: "codex", mode: "draft" } as unknown as Session;
    for (const [codexHome, want] of [[join(tmp, "codex-home-link"), real], [join(tmp, "nowhere"), undefined]] as const) {
      const scope = await Effect.runPromise(Scope.make());
      try {
        const deps: SessionSandboxDeps = { ...sandboxDeps(), serverData: data, projectDirOf: () => project, parent: parent(codexHome) };
        const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(session, "codex", deps)));
        const detect = await Effect.runPromise(Scope.provide(scope)(openHostSandbox("detect", "codex", deps)));
        for (const [name, got] of [["session", await seen(box, { cliHome: true, codexHome: "chosen" })], ["account read", await seen(detect, { cliHome: true })]] as const) {
          if (want !== undefined) expect(got, name).toBe(want);
          else {
            expect(got, name).toContain("codeModeHostHome");
            expect(got, name).toContain(codexHome);
          }
        }
      } finally {
        await Effect.runPromise(Scope.close(scope, Exit.void));
      }
    }
  });
});

describe("a verbatim volume root is fully qualified (#831, sixth review)", () => {
  const G = "0f4c9a3e-12ab-4cde-9f01-23456789abcd";
  test("accepted: \\\\?\\Volume{GUID}\\ and a path under it", () => {
    for (const p of [`\\\\?\\Volume{${G}}\\`, `\\\\?\\Volume{${G}}\\Users\\u\\.codex`, `\\\\?\\Volume{${G.toUpperCase()}}\\x`]) expect(fullyQualified(p, "win32"), p).toBe(true);
  });
  test("refused: no root separator, another GUID shape, a device path", () => {
    for (const p of [`\\\\?\\Volume{${G}}`, `\\\\?\\Volume{${G.slice(0, -1)}}\\x`, `\\\\?\\Volume{${G.replace("0f4c", "zz4c")}}\\x`, `\\\\?\\Volume{${G.replaceAll("-", "")}}\\x`, `\\\\?\\Volume${G}\\x`, `\\\\.\\Volume{${G}}\\x`, `\\\\?\\Volume{}\\x`]) expect(fullyQualified(p, "win32"), p).toBe(false);
  });
});

describe("a denied grant that holds the host: its file or a folder above it (#831, lane c's review)", () => {
  const refusal = (path: string, root: string, field = "toolchains") => finError("SANDBOX_UNAVAILABLE", "the agent sandbox cannot be built", { profile: "agent", os: "linux", need: `${field}: ${path} is inside the denied path ${root}` } as never);
  const host = { path: "/u/.local/bin/codex-code-mode-host", real: "/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex-code-mode-host", trusted: true, codex: "/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex" } as const;
  test("the host's own file, its folder or the npm platform-triple folder: codeModeHostDenied, naming the refused path", () => {
    for (const refused of [host.real, "/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin", "/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl"]) {
      const e = hostDeniedRefusal(refusal(refused, "/u/.npm"), host, "linux");
      expect(e, refused).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "codeModeHostDenied", at: host.path } });
      expect(e.message, refused).toContain(`lies in ${refused}, inside /u/.npm`);
    }
    // Windows: an ancestor compared component by component.
    const win = { ...host, path: "C:\\p\\codex-code-mode-host.exe", real: "C:\\p\\vendor\\t\\bin\\codex-code-mode-host.exe", codex: "C:\\p\\vendor\\t\\bin\\codex.exe" };
    expect(hostDeniedRefusal(refusal("C:\\p\\vendor\\t", "C:\\p"), win, "win32")).toMatchObject({ details: { reason: "codeModeHostDenied" } });
  });
  test("another path (a sibling with a shared prefix, another file, below the host) or another refusal: as it is", () => {
    for (const refused of ["/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin-other", "/u/.npm/lib/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex", `${host.real}/x`, "/opt/node"]) {
      const e = refusal(refused, "/u/.npm");
      expect(hostDeniedRefusal(e, host, "linux"), refused).toBe(e);
    }
    const other = finError("SANDBOX_UNAVAILABLE", "no Seatbelt", { profile: "agent", need: "Seatbelt" } as never);
    expect(hostDeniedRefusal(other, host, "linux")).toBe(other);
    const internal = finError("INTERNAL", "boom", {} as never);
    expect(hostDeniedRefusal(internal, host, "linux")).toBe(internal);
    expect(hostDeniedRefusal(refusal(host.real, "/u/.npm"), undefined, "linux").code).toBe("SANDBOX_UNAVAILABLE");
  });
});

describe("hard links and the host's one-file grant (#831, lane c's review)", () => {
  test.skipIf(NO_FAKE || WIN)("a package store's hard-linked host (mise, pnpm: nlink 2) is accepted; a link added or a swap through one is caught by the identity", () => {
    const fake = installFake("hard");
    const real = realpathSync(fake.bin);
    const host = join(fake.dir, HOST);
    // As mise's and pnpm's stores lay it out: the host has a second name in the store.
    mkdirSync(join(tmp, "store"));
    linkSync(host, join(tmp, "store", "host-blob"));
    expect(statSync(host).nlink).toBe(2);
    const checked = checkCodeModeHost(real, { platform: process.platform });
    expect(checked).toMatchObject({ path: host, real: host, trusted: true });
    expect(recheckCodeModeHost(checked, process.platform)).toBe(host);
    // A further name added after detection changes the inode's ctime: refused (a launch re-detects).
    linkSync(host, join(tmp, "store", "another-name"));
    expect(() => recheckCodeModeHost(checked, process.platform)).toThrow(expect.objectContaining({ message: expect.stringContaining("another file now") }));
    // A swap for another file's hard link: another inode, refused.
    const fresh = checkCodeModeHost(real, { platform: process.platform });
    writeFileSync(join(tmp, "store", "other"), "x", { mode: 0o755 });
    linkSync(join(tmp, "store", "other"), join(fake.dir, "swap"));
    renameSync(join(fake.dir, "swap"), host);
    expect(() => recheckCodeModeHost(fresh, process.platform)).toThrow(expect.objectContaining({ message: expect.stringContaining("another file now") }));
  });
});
