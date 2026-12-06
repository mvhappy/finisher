// The evidence for Codex's code-mode host (#831, Codex review of fb9170507; spec 7 §4.6,
// `codex/host.ts`): the package manifest is granted at its own path only, never a link's target;
// the release a manifest names is required, the host is the codex's own package's, and both are
// checked again at launch.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, win32 } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type CodexDetectDeps, detectCodex, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { checkCodeModeHost, checkCodeModeHostVersion, codeModeHostName, codexLaunchGuard, type HostFs, recheckCodeModeHost, resolveCodeModeHost } from "../src/agent/codex/host.ts";
import { codexLayoutVerdict, MANIFEST_READ_CAP, NODE_HOST_FS, wingetManifestVerdict } from "../src/agent/codex/host-resolve.ts";
import { referenceSchema } from "../src/agent/codex/drift.ts";
import { type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { openSessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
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
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-evidence-")));
});
afterEach(() => {
  invalidateCodexDetection();
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });

function sandboxDeps(): SessionSandboxDeps {
  const data = join(tmp, "data");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "codex-home"), { recursive: true, mode: 0o700 });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: ABSENT_HOME, LANG: "C.UTF-8", CODEX_HOME: join(tmp, "codex-home") };
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
}

const pinDeps = (): PinDeps => ({ env: {}, testHooks: true, version: PIN, exists: (p) => existsSync(p) });
/** The user's Codex at `path` found by the search (`agents.codex.path`): the real trust check runs. */
const searched = (path: string): CodexDetectDeps => ({ sandbox: sandboxDeps(), settings: () => ({ enabled: true, path }), pin: pinDeps(), pathEnv: "" });

/** npm's platform package: `<tmp>/<name>/codex-package.json` beside `bin/{codex,codex-code-mode-host}`. */
function pkg(name: string): { pkg: string; bin: string; host: string; manifest: string } {
  const dir = join(tmp, name);
  const binDir = join(dir, "bin");
  mkdirSync(binDir, { recursive: true, mode: 0o755 });
  const bin = installFakeCodex(binDir, tmp, { observed: join(binDir, "observed.json"), version: PIN });
  const manifest = join(dir, "codex-package.json");
  writeFileSync(manifest, JSON.stringify({ layoutVersion: 1, version: PIN }));
  return { pkg: dir, bin, host: join(binDir, HOST), manifest };
}

async function failure(e: Effect.Effect<unknown, FinError>): Promise<FinError> {
  const exit = await Effect.runPromiseExit(e);
  if (!Exit.isFailure(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit)}`);
  const err = exit.cause.reasons.map((r) => (r._tag === "Fail" ? r.error : undefined)).find((x) => x !== undefined);
  if (err === undefined) throw new Error(`no failure in ${String(exit.cause)}`);
  return err;
}

describe("the package manifest: its own file at the package, never a link's target (blocker 2)", () => {
  test.skipIf(NO_FAKE || WIN)("a_linked_manifest_is_a_broken_install_and_never_in_extraRead", async () => {
    const p = pkg("npm");
    expect(await Effect.runPromise(detectCodex(searched(p.bin)))).toMatchObject({ version: PIN, host: { manifest: p.manifest } });
    // The session's grants: the host as its helper and in extraRead, the manifest as packageManifest only.
    const host = checkCodeModeHost(realpathSync(p.bin), { platform: process.platform });
    const guard = codexLaunchGuard({ ...located(p.bin), host }, process.platform, { starts: true });
    expect(guard).toMatchObject({ extraRead: [p.host], helper: p.host, packageManifest: p.manifest });
    // The manifest a link to an unrelated file outside every denied path, naming the right release.
    const unrelated = join(tmp, "elsewhere", "notes.json");
    mkdirSync(join(tmp, "elsewhere"));
    writeFileSync(unrelated, JSON.stringify({ version: PIN }));
    unlinkSync(p.manifest);
    symlinkSync(unrelated, p.manifest);
    invalidateCodexDetection();
    const e = await failure(detectCodex(searched(p.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "codeModeHostMismatch", at: p.host } });
    expect(e.message).toContain("is a link");
    expect(e.fix).toContain("update or repair your Codex install");
    const linked = checkCodeModeHost(realpathSync(p.bin), { platform: process.platform });
    expect(linked.manifestLinked).toBe(true);
    const g = codexLaunchGuard({ ...located(p.bin), host: linked }, process.platform, { starts: true });
    expect(g.extraRead).toEqual([p.host]);
    expect(JSON.stringify(g.extraRead)).not.toContain(unrelated);
  });

  test.skipIf(WIN)("the_spawn_refuses_a_manifest_that_is_not_a_regular_file_at_its_own_path", async () => {
    const data = join(tmp, "sdata");
    const project = join(tmp, "P");
    for (const d of [data, project]) mkdirSync(d, { recursive: true, mode: 0o700 });
    const real = join(tmp, "pkg", "codex-package.json");
    mkdirSync(join(tmp, "pkg"));
    writeFileSync(real, "{}");
    const unrelated = join(tmp, "unrelated.json");
    writeFileSync(unrelated, "{}");
    symlinkSync(unrelated, join(tmp, "pkg", "linked.json"));
    symlinkSync(join(tmp, "pkg"), join(tmp, "pkglink"));
    const session = { id: "01S0000000000000000000000F", projectId: "01P0000000000000000000000F", harness: "codex", mode: "draft" } as unknown as Session;
    const scope = await Effect.runPromise(Scope.make());
    try {
      const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(session, "codex", { ...sandboxDeps(), serverData: data, projectDirOf: () => project })));
      const spawn = (packageManifest: string) => Effect.runPromiseExit(box.spawn(["/usr/bin/true"], { cwd: box.workspace, stdio: "pipe", packageManifest }));
      expect(Exit.isSuccess(await spawn(real))).toBe(true);
      // A link at the manifest's path, a link above it, a folder, nothing: refused before any grant.
      for (const bad of [join(tmp, "pkg", "linked.json"), join(tmp, "pkglink", "codex-package.json"), join(tmp, "pkg"), join(tmp, "pkg", "missing.json")]) {
        const exit = await spawn(bad);
        expect(Exit.isFailure(exit), bad).toBe(true);
        expect(JSON.stringify(exit), bad).toContain("codeModeHostMismatch");
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

/** What `f` throws, else `undefined`. */
function thrown(f: () => unknown): FinError | undefined {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  return undefined;
}

/** The host detection checks in the package `/a` whose manifest reads `text` (a fake file system). */
function withManifest(text: string | undefined) {
  const files = new Set(["/a/bin/codex", "/a/bin/codex-code-mode-host", "/a/codex-package.json"]);
  const dirs = ["/a", "/a/bin"];
  const fs: HostFs = { isFile: (p) => files.has(p), isDir: (p) => dirs.includes(p), read: (p) => (p === "/a/codex-package.json" ? text : undefined), realpath: (p) => (files.has(p) || dirs.includes(p) ? p : undefined), exists: (p) => files.has(p) || dirs.includes(p) };
  return checkCodeModeHost("/a/bin/codex", { platform: "linux", fs, isFile: fs.isFile });
}

describe("the release evidence fails closed (blocker 3)", () => {
  test("an_empty_malformed_or_versionless_manifest_is_a_mismatch", () => {
    for (const text of [undefined, "", "{", "null", "[]", "{}", '{"version":""}', '{"version":7}', '{"version":"latest"}']) {
      const h = withManifest(text);
      const e = thrown(() => checkCodeModeHostVersion(h, "1.0.0"));
      expect(e, String(text)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: h.path, version: "1.0.0" } });
      expect(e?.message, String(text)).toContain("names no release");
    }
    expect(() => checkCodeModeHostVersion(withManifest('{"version":"1.0.0"}'), "1.0.0")).not.toThrow();
    // No package at all: presence only.
    expect(() => checkCodeModeHostVersion({ path: "/a/codex-code-mode-host", codex: "/a/codex" }, "1.0.0")).not.toThrow();
  });

  test.skipIf(NO_FAKE || WIN)("an_empty_manifest_refuses_detection", async () => {
    const p = pkg("empty");
    writeFileSync(p.manifest, "");
    const e = await failure(detectCodex(searched(p.bin)));
    expect(e).toMatchObject({ details: { reason: "codeModeHostMismatch", at: p.host, version: PIN } });
  });

  test.skipIf(NO_FAKE || WIN)("a_codex_of_no_package_whose_host_links_into_a_package_is_a_mismatch", async () => {
    // A bare `codex` (no manifest beside its folder); its host a link into an npm package of the same release.
    const bare = join(tmp, "bare");
    mkdirSync(bare, { mode: 0o755 });
    const bin = installFakeCodex(bare, tmp, { observed: join(bare, "observed.json"), version: PIN });
    const other = pkg("other");
    unlinkSync(join(bare, HOST));
    symlinkSync(other.host, join(bare, HOST));
    const e = await failure(detectCodex(searched(bin)));
    expect(e).toMatchObject({ details: { reason: "codeModeHostMismatch", at: join(bare, HOST), version: PIN } });
    expect(e.message).toContain(`another Codex package (${other.pkg})`);
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_rechecks_the_manifest: its release, its file, a link, its absence", () => {
    const p = pkg("relaunch");
    const real = realpathSync(p.bin);
    const fresh = () => checkCodeModeHost(real, { platform: process.platform });
    let checked = fresh();
    expect(checked).toMatchObject({ manifest: p.manifest, manifestVersion: PIN, manifestIdentity: expect.anything() });
    expect(recheckCodeModeHost(checked, process.platform)).toBe(p.host);
    const changed = (why: string) => {
      const e = thrown(() => recheckCodeModeHost(checked, process.platform));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: p.host } });
      expect(e?.message, why).toContain(why);
    };
    // Another release written in place (same inode, new contents).
    writeFileSync(p.manifest, JSON.stringify({ layoutVersion: 1, version: "0.1.0" }));
    changed("is another file now");
    // The same text, a new file: the identity decides.
    checked = fresh();
    const text = JSON.stringify({ layoutVersion: 1, version: PIN });
    writeFileSync(p.manifest, text);
    checked = fresh();
    unlinkSync(p.manifest);
    writeFileSync(p.manifest, text);
    changed("is another file now");
    // A link at the manifest's path, to a file of the same release elsewhere.
    checked = fresh();
    const elsewhere = join(tmp, "elsewhere.json");
    writeFileSync(elsewhere, text);
    unlinkSync(p.manifest);
    symlinkSync(elsewhere, p.manifest);
    changed("no longer a regular file there");
    // Gone: Codex would see no package.
    unlinkSync(p.manifest);
    changed("its codex's package is now none");
  });

  test.skipIf(NO_FAKE || WIN)("a_manifest_rewritten_after_the_evidence_checks_is_refused_at_the_exec", () => {
    // Codex review of 05ec2424a, the same class at the other stage: the manifest's identity and
    // release are checked before the child home's resolution; one rewritten in between (here when
    // the guard resolves the child's home) must not pass on the earlier reading.
    const p = pkg("rewritten");
    const real = realpathSync(p.bin);
    const home = join(tmp, "child-home");
    mkdirSync(home, { recursive: true });
    const checked = checkCodeModeHost(real, { platform: process.platform });
    let inject: string | undefined;
    const fs: HostFs = {
      ...NODE_HOST_FS,
      realpath: (q) => {
        // Once, before the child home's reading (a rewrite during it is `agent-codex-host-reading`'s).
        if (q === home && inject !== undefined) {
          writeFileSync(p.manifest, inject);
          inject = undefined;
        }
        return NODE_HOST_FS.realpath(q);
      },
    };
    const child = { CODEX_HOME: home };
    // Nothing changes: the launch goes ahead.
    expect(recheckCodeModeHost(checked, process.platform, fs, child)).toBe(p.host);
    inject = JSON.stringify({ layoutVersion: 1, version: "0.1.0" });
    const e = thrown(() => recheckCodeModeHost(checked, process.platform, fs, child));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: p.host } });
    expect(e?.message).toContain(`what Codex's resolver sees changed while Finisher checked it`);
  });
});

describe("concurrent detection returns the evidence its verdict checked (Codex review of 3bd3cfb15)", () => {
  test.skipIf(NO_FAKE || WIN)("a_caller_joining_a_flight_returns_the_host_that_flight_checked", async () => {
    // A's flight checks A's host; B, joining it, captured its own after the host was relinked into
    // another package, which no release check saw: B returns the flight's host, never its own.
    const p = pkg("flight");
    const other = pkg("other");
    const original = realpathSync(p.host);
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let entered!: () => void;
    const inSchema = new Promise<void>((r) => (entered = r));
    let joined!: () => void;
    const bChecked = new Promise<void>((r) => (joined = r));
    let hostChecks = 0;
    const d: CodexDetectDeps = {
      ...searched(p.bin),
      trust: (path) => {
        if (path === p.host && ++hostChecks === 2) joined();
        return undefined;
      },
      schema: async () => {
        entered();
        await gate;
        return referenceSchema(PIN);
      },
    };
    const a = Effect.runPromise(detectCodex(d));
    await inSchema;
    unlinkSync(p.host);
    symlinkSync(other.host, p.host);
    const b = Effect.runPromise(detectCodex(d));
    await bChecked;
    // B's host check and its join of the flight run in one step; let it finish before A's verdict.
    await new Promise((r) => setImmediate(r));
    release();
    const [ra, rb] = await Promise.all([a, b]);
    expect(ra.host).toMatchObject({ real: original });
    expect(ra.host?.foreign).toBeUndefined();
    expect(rb.host).toEqual(ra.host);
    expect(rb.host?.foreign).toBeUndefined();
    // B's own capture, fresh, is refused: the evidence it would have returned was never checked.
    invalidateCodexDetection();
    const e = await failure(detectCodex(searched(p.bin)));
    expect(e).toMatchObject({ details: { reason: "codeModeHostMismatch", at: p.host } });
  });
});

describe("the release evidence at launch and in every layout (Codex review of 3bd3cfb15)", () => {
  test("a_manifest_version_is_a_whole_semver_version", () => {
    const h = { path: "/a/bin/codex-code-mode-host", codex: "/a/bin/codex", manifest: "/a/codex-package.json" };
    for (const v of ["1.0.0garbage", "1.0.0.1", " 1.0.0", "1.0.0 ", "v1.0.0", "01.0.0", "1.0.0-", "1.0.0+"]) {
      const e = thrown(() => checkCodeModeHostVersion({ ...h, manifestVersion: v }, "1.0.0"));
      expect(e?.message, v).toContain("names no release");
    }
    for (const v of ["1.0.0", "1.0.0-alpha.1", "1.0.0+build.7"]) expect(() => checkCodeModeHostVersion({ ...h, manifestVersion: v }, "1.0.0"), v).not.toThrow();
  });

  test("a_flat_windows_layout_in_a_bin_folder_with_a_manifest_codex_rejects_is_a_mismatch", () => {
    // WinGet's flat layout (the manifest beside codex.exe) in a folder named `bin`: a manifest
    // Codex's resolver rejects gave no layout, so the sibling host was taken as a package-less one.
    const dir = "C:\\w\\bin";
    const manifest = `${dir}\\codex-package.json`;
    const valid = JSON.stringify({ layoutVersion: 1, entrypoint: "codex.exe", version: "1.0.0" });
    const files = new Map<string, string>([
      [`${dir}\\codex.exe`, ""],
      [`${dir}\\codex-code-mode-host.exe`, ""],
    ]);
    const fs: HostFs = { isFile: (p) => files.has(p), isDir: (p) => p === dir, read: (p) => files.get(p), realpath: (p) => (files.has(p) || p === dir ? p : undefined), exists: (p) => files.has(p) || p === dir };
    const check = () => checkCodeModeHost(`${dir}\\codex.exe`, { platform: "win32", fs, isFile: fs.isFile });
    // Each one Codex rejects, none the valid text (Codex review of ed5b71bb3: the fixture must differ).
    const rejected = {
      truncated: valid.slice(0, -1),
      "another entrypoint": JSON.stringify({ layoutVersion: 1, entrypoint: "other.exe", version: "1.0.0" }),
      "another layout version": JSON.stringify({ layoutVersion: 2, entrypoint: "codex.exe", version: "1.0.0" }),
    };
    for (const [why, text] of Object.entries(rejected)) {
      expect(text, why).not.toBe(valid);
      files.set(manifest, text);
      const host = check();
      expect(host, why).toMatchObject({ path: `${dir}\\codex-code-mode-host.exe`, manifestRejected: manifest });
      expect(host.manifest, why).toBeUndefined();
      const e = thrown(() => checkCodeModeHostVersion(host, "1.0.0"));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: host.path, version: "1.0.0" } });
      expect(e?.message, why).toContain("not one Codex accepts");
    }
    // Well formed, it is WinGet's package: its release is checked.
    files.set(manifest, valid);
    const ok = check();
    expect(ok).toMatchObject({ manifest });
    expect(ok.manifestRejected).toBeUndefined();
    expect(() => checkCodeModeHostVersion(ok, "1.0.0")).not.toThrow();
  });

  /** A fake file system of `files` and `dirs`, plus `manifest` as a dangling link or a folder (`isFile`/`isDir`, which follow links, miss the link). */
  const withEntry = (files: readonly string[], dirs: readonly string[], manifest: string, kind: "link" | "folder"): HostFs => {
    const dir = (p: string) => dirs.includes(p) || (kind === "folder" && p === manifest);
    return { isFile: (p) => files.includes(p), isDir: dir, read: () => undefined, realpath: (p) => (files.includes(p) || dir(p) ? p : undefined), exists: (p) => files.includes(p) || dirs.includes(p) || p === manifest };
  };

  test("a_present_but_unusable_manifest_is_never_package_less_in_any_layout", () => {
    // Codex review of ed5b71bb3: a dangling `codex-package.json` gave no layout, and the usable
    // sibling host was accepted as a package-less one, with no release check.
    const layouts: readonly { name: string; platform: NodeJS.Platform; codex: string; host: string; dirs: string[]; manifest: string }[] = [
      { name: "WinGet flat", platform: "win32", codex: "C:\\w\\codex.exe", host: "C:\\w\\codex-code-mode-host.exe", dirs: ["C:\\w"], manifest: "C:\\w\\codex-package.json" },
      { name: "Windows bin", platform: "win32", codex: "C:\\p\\bin\\codex.exe", host: "C:\\p\\bin\\codex-code-mode-host.exe", dirs: ["C:\\p", "C:\\p\\bin"], manifest: "C:\\p\\codex-package.json" },
      { name: "POSIX bin", platform: "linux", codex: "/p/bin/codex", host: "/p/bin/codex-code-mode-host", dirs: ["/p", "/p/bin"], manifest: "/p/codex-package.json" },
      { name: "codex-resources", platform: "linux", codex: "/p/codex-resources/codex", host: "/p/codex-resources/codex-code-mode-host", dirs: ["/p", "/p/bin", "/p/codex-resources"], manifest: "/p/codex-package.json" },
      { name: "macOS bundle", platform: "darwin", codex: "/p/CodexCLI.app/Contents/MacOS/codex", host: "/p/CodexCLI.app/Contents/MacOS/codex-code-mode-host", dirs: ["/p", "/p/bin", "/p/CodexCLI.app/Contents/MacOS"], manifest: "/p/codex-package.json" },
    ];
    for (const l of layouts) {
      for (const kind of ["link", "folder"] as const) {
        const why = `${l.name}, ${kind}`;
        const fs = withEntry([l.codex, l.host], l.dirs, l.manifest, kind);
        const host = checkCodeModeHost(l.codex, { platform: l.platform, fs, isFile: fs.isFile });
        expect(host, why).toMatchObject({ path: l.host, manifestRejected: l.manifest });
        expect(host.manifest, why).toBeUndefined();
        const e = thrown(() => checkCodeModeHostVersion(host, "1.0.0"));
        expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: l.host, version: "1.0.0" } });
        expect(e?.message, why).toContain("not one Codex accepts");
      }
      // No entry there at all: no package, presence only.
      const none: HostFs = { ...withEntry([l.codex, l.host], l.dirs, l.manifest, "link"), exists: (p) => p === l.codex || p === l.host || l.dirs.includes(p) };
      const bare = checkCodeModeHost(l.codex, { platform: l.platform, fs: none, isFile: none.isFile });
      expect(bare.manifestRejected, l.name).toBeUndefined();
      expect(() => checkCodeModeHostVersion(bare, "1.0.0"), l.name).not.toThrow();
    }
  });

  test.skipIf(NO_FAKE || WIN)("a_dangling_or_folder_manifest_beside_a_posix_package_refuses_detection", async () => {
    const p = pkg("dangling");
    unlinkSync(p.manifest);
    symlinkSync(join(tmp, "gone.json"), p.manifest);
    let e = await failure(detectCodex(searched(p.bin)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "codex", reason: "codeModeHostMismatch", at: p.host, version: PIN } });
    expect(e.message).toContain("not one Codex accepts");
    unlinkSync(p.manifest);
    mkdirSync(p.manifest);
    invalidateCodexDetection();
    e = await failure(detectCodex(searched(p.bin)));
    expect(e).toMatchObject({ details: { reason: "codeModeHostMismatch", at: p.host } });
    expect(e.message).toContain("not one Codex accepts");
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_refuses_a_posix_manifest_turned_into_a_dangling_link", () => {
    const p = pkg("relink");
    const checked = checkCodeModeHost(realpathSync(p.bin), { platform: process.platform });
    expect(recheckCodeModeHost(checked, process.platform)).toBe(p.host);
    unlinkSync(p.manifest);
    symlinkSync(join(tmp, "gone.json"), p.manifest);
    const e = thrown(() => recheckCodeModeHost(checked, process.platform));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: p.host } });
    expect(e?.message).toContain("does not accept is now at");
  });

  test("a_windows_launch_refuses_a_sibling_manifest_that_appeared_after_a_package_less_detection", () => {
    // The host's path maps to a real file, so the recheck can take its identity.
    const real = join(tmp, "host.exe");
    writeFileSync(real, "");
    const dir = "C:\\w";
    const [codex, host, manifest] = [`${dir}\\codex.exe`, `${dir}\\codex-code-mode-host.exe`, `${dir}\\codex-package.json`];
    const files = new Map<string, string>([
      [codex, ""],
      [host, ""],
    ]);
    let dangling = false;
    const fs: HostFs = {
      isFile: (p) => files.has(p),
      isDir: (p) => p === dir,
      read: (p) => files.get(p),
      realpath: (p) => (p === host ? real : files.has(p) || p === dir ? p : undefined),
      exists: (p) => files.has(p) || p === dir || (dangling && p === manifest),
    };
    const checked = checkCodeModeHost(codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(checked.manifest).toBeUndefined();
    expect(checked.manifestRejected).toBeUndefined();
    expect(recheckCodeModeHost(checked, "win32", fs)).toBe(real);
    const refused = (why: string, expected: string) => {
      const e = thrown(() => recheckCodeModeHost(checked, "win32", fs));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: host } });
      expect(e?.message, why).toContain(expected);
    };
    dangling = true;
    refused("a dangling link", `does not accept is now at ${manifest}`);
    dangling = false;
    files.set(manifest, '{"layoutVersion":1,"entrypoint":"other.exe","version":"1.0.0"}');
    refused("another entrypoint", `does not accept is now at ${manifest}`);
    files.set(manifest, '{"layoutVersion":1,"entrypoint":"codex.exe","version":"1.0.0"}');
    refused("a valid package", `its codex's package is now ${dir}`);
    files.delete(manifest);
    expect(recheckCodeModeHost(checked, "win32", fs)).toBe(real);
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_recomputes_the_hosts_package", () => {
    // A codex of no package whose host links to `other/bin`'s, `other` no package at detection.
    const bare = join(tmp, "bare");
    mkdirSync(bare, { mode: 0o755 });
    const bin = installFakeCodex(bare, tmp, { observed: join(bare, "observed.json"), version: PIN });
    const other = join(tmp, "other");
    mkdirSync(join(other, "bin"), { recursive: true, mode: 0o755 });
    installFakeCodex(join(other, "bin"), tmp, { observed: join(other, "observed.json"), version: PIN });
    unlinkSync(join(bare, HOST));
    symlinkSync(join(other, "bin", HOST), join(bare, HOST));
    const checked = checkCodeModeHost(realpathSync(bin), { platform: process.platform });
    expect(checked.foreign).toBeUndefined();
    // No release refuses it; the link does (a session's sandbox is granted the file alone).
    expect(thrown(() => checkCodeModeHostVersion(checked, PIN))).toMatchObject({ details: { reason: "codeModeHostLinked", at: join(bare, HOST) } });
    expect(recheckCodeModeHost(checked, process.platform)).toBe(join(other, "bin", HOST));
    // `other` becomes a package: its host is another package's, at launch as at detection.
    writeFileSync(join(other, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: PIN }));
    const e = thrown(() => recheckCodeModeHost(checked, process.platform));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: join(bare, HOST) } });
    expect(e?.message).toContain(`another Codex package (${other})`);
    expect(checkCodeModeHost(realpathSync(bin), { platform: process.platform }).foreign).toBe(other);
  });

  test.skipIf(NO_FAKE || WIN)("a_launch_compares_the_release_apart_from_the_manifests_identity", () => {
    // The same file (identity unchanged) read as naming another release: refused on the release alone.
    const p = pkg("release");
    const checked = checkCodeModeHost(realpathSync(p.bin), { platform: process.platform });
    // The same descriptor's identity, its bytes read as `v` (the reading takes both from one opening).
    const reads = (v: string): HostFs => ({ ...NODE_HOST_FS, open: (f) => ({ ...NODE_HOST_FS.open!(f), ...(f === p.manifest ? { text: JSON.stringify({ layoutVersion: 1, version: v }) } : {}) }) });
    expect(recheckCodeModeHost(checked, process.platform, reads(`${PIN}+other.build`))).toBe(p.host);
    for (const v of ["0.1.0", `${PIN}garbage`]) {
      const e = thrown(() => recheckCodeModeHost(checked, process.platform, reads(v)));
      expect(e?.message, v).toContain("names another release now");
    }
  });
});

// The fake file systems below match names exactly: Windows' case-insensitive lookup (`Bin`,
// `CODEX-PACKAGE.JSON`) is not exercised here.
describe("Windows manifests as Codex's resolver reads them (Codex review of be8ea51ba)", () => {
  test("a_package_less_codexs_host_in_another_flat_package_in_a_bin_folder_is_foreign_at_detection_and_launch", () => {
    // A codex of no package (`C:\bare`) whose host resolves into WinGet's flat layout in a folder
    // named `bin` (`other/bin/codex-package.json` beside the host): that package's, not the codex's.
    // The host's file is a real one, so the launch's recheck can take its identity; `win32` paths
    // take its `/` as a separator.
    const otherBin = join(tmp, "other", "bin");
    mkdirSync(otherBin, { recursive: true });
    const real = join(otherBin, "codex-code-mode-host.exe");
    writeFileSync(real, "");
    const flat = win32.join(otherBin, "codex-package.json");
    const [codex, host] = ["C:\\bare\\codex.exe", "C:\\bare\\codex-code-mode-host.exe"];
    let present = false;
    const files = new Set([codex, host]);
    const fs: HostFs = {
      isFile: (p) => files.has(p),
      isDir: (p) => p === "C:\\bare",
      read: () => undefined,
      realpath: (p) => (p === host ? real : files.has(p) || p === "C:\\bare" ? p : undefined),
      exists: (p) => files.has(p) || p === "C:\\bare" || (present && p === flat),
    };
    const clean = checkCodeModeHost(codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(clean).toMatchObject({ path: host, real });
    expect(clean.foreign).toBeUndefined();
    expect(recheckCodeModeHost(clean, "win32", fs)).toBe(real);
    present = true;
    // At launch: the package that appeared around the same file since detection.
    const e = thrown(() => recheckCodeModeHost(clean, "win32", fs));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: host } });
    expect(e?.message).toContain(`another Codex package (${win32.dirname(flat)})`);
    // At detection.
    const foreign = checkCodeModeHost(codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(foreign.foreign).toBe(win32.dirname(flat));
    const m = thrown(() => checkCodeModeHostVersion(foreign, "1.0.0"));
    expect(m).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: host, version: "1.0.0" } });
  });

  /** WinGet's flat folder `C:\w` with a host in `codex-resources` and another beside `codex.exe`, its manifest `text`. */
  const twoHosts = (text: string) => {
    const dir = "C:\\w";
    const files = new Map<string, string>([
      [`${dir}\\codex.exe`, ""],
      [`${dir}\\codex-resources\\codex-code-mode-host.exe`, ""],
      [`${dir}\\codex-code-mode-host.exe`, ""],
      [`${dir}\\codex-package.json`, text],
    ]);
    const dirs = [dir, `${dir}\\codex-resources`];
    const fs: HostFs = { isFile: (p) => files.has(p), isDir: (p) => dirs.includes(p), read: (p) => files.get(p), realpath: (p) => (files.has(p) || dirs.includes(p) ? p : undefined), exists: (p) => files.has(p) || dirs.includes(p) };
    return { fs, files, codex: `${dir}\\codex.exe`, resources: `${dir}\\codex-resources\\codex-code-mode-host.exe`, sibling: `${dir}\\codex-code-mode-host.exe`, manifest: `${dir}\\codex-package.json` };
  };
  const manifest = (layoutVersion: string, more = "") => `{"layoutVersion":${layoutVersion},"entrypoint":"codex.exe","version":"1.0.0"${more}}`;

  const deep = (n: number) => `${"[".repeat(n)}${"]".repeat(n)}`;
  /**
   * Manifests where `JSON.parse` and the codex binary's serde_json (1.0.149, `arbitrary_precision`)
   * may read apart: Finisher cannot tell which host Codex starts (Codex reviews of be8ea51ba and
   * 88067b937).
   */
  const uncertain: Record<string, string> = {
    // Review of 88067b937, 1: JSON.parse sees only a duplicate's last value; serde_json parses the
    // first, rejects it, and starts the sibling host.
    "a duplicate whose first value is a lone surrogate": manifest("1", ',"note":"\\ud800","note":"ok"'),
    "a duplicate whose first value is 128 levels deep": manifest("1", `,"deep":${deep(127)},"deep":0`),
    // Review of 88067b937, 2: serde_json's private number token.
    "a serde_json number object as layoutVersion": manifest('{"$serde_json::private::Number":"1"}'),
    "a serde_json number object in another field": manifest("1", ',"note":{"$serde_json::private::Number":false}'),
    "an escaped serde_json key": manifest("1", ',"note":{"\\u0024serde_json::private::Number":"2"}'),
    "a duplicate key spelled with an escape": manifest("1", ',"note":1,"\\u006eote":2'),
    "a duplicate key in a nested object": manifest("1", ',"o":{"a":1,"a":2}'),
    "a duplicate key holding an escaped quote": manifest("1", ',"a\\"b":1,"a\\u0022b":2'),
    "a duplicate key ending in an escaped backslash": manifest("1", ',"a\\\\":1,"a\\u005c":2'),
    "a later 1.0 wins": `{"layoutVersion":1,"entrypoint":"codex.exe","version":"1.0.0","layoutVersion":1.0}`,
    "a later 1 wins": `{"layoutVersion":1.0,"entrypoint":"codex.exe","version":"1.0.0","layoutVersion":1}`,
    "1.0": manifest("1.0"),
    "1e0": manifest("1e0"),
    "1E0": manifest("1E0"),
    "10e-1": manifest("10e-1"),
    "1.00": manifest("1.00"),
    "a lone surrogate in a value": manifest("1", ',"note":"\\ud800"'),
    "a lone surrogate in a key": manifest("1", ',"\\udc00":0'),
    "128 levels of nesting": manifest("1", `,"deep":${deep(127)}`),
    "65 levels of nesting": manifest("1", `,"deep":${deep(64)}`),
  };

  test("a_winget_entrypoint_matches_the_on-disk_name_codex_sees_never_the_configured_spelling", () => {
    // Codex review of d13a71c26: Codex compares the manifest's `entrypoint` with its canonical
    // executable's file name (`std::fs::canonicalize`: `GetFinalPathNameByHandleW`, the on-disk
    // spelling); a setting spelled in another case names the same file on Windows.
    const disk = "C:\\w\\Codex-x86_64-pc-windows-msvc.exe";
    const given = "C:\\w\\codex-x86_64-pc-windows-msvc.exe";
    const winget = (entrypoint: string) => {
      const files = new Map<string, string>([
        [disk, ""],
        ["C:\\w\\codex-resources\\codex-code-mode-host.exe", ""],
        ["C:\\w\\codex-code-mode-host.exe", ""],
        ["C:\\w\\codex-package.json", `{"layoutVersion":1,"entrypoint":"${entrypoint}","version":"1.0.0"}`],
      ]);
      const dirs = ["C:\\w", "C:\\w\\codex-resources"];
      // A case-folding file system: any spelling finds the entry, `realpath` gives the disk's.
      const onDisk = (p: string) => [...files.keys(), ...dirs].find((k) => k.toLowerCase() === p.toLowerCase());
      const fs: HostFs = { isFile: (p) => files.has(onDisk(p) ?? ""), isDir: (p) => dirs.includes(onDisk(p) ?? ""), read: (p) => files.get(onDisk(p) ?? ""), realpath: onDisk, exists: (p) => onDisk(p) !== undefined };
      return fs;
    };
    // The manifest spelled as configured, not as on disk: Codex rejects it and starts the sibling.
    const lower = winget("codex-x86_64-pc-windows-msvc.exe");
    const r = resolveCodeModeHost(given, "win32", undefined, lower);
    expect(r).toMatchObject({ path: "C:\\w\\codex-code-mode-host.exe", found: true });
    expect(r.layout).toBeUndefined();
    const host = checkCodeModeHost(given, { platform: "win32", fs: lower, isFile: lower.isFile });
    expect(host.manifestRejected).toBe("C:\\w\\codex-package.json");
    expect(thrown(() => checkCodeModeHostVersion(host, "1.0.0"))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch" } });
    // Spelled as on disk: Codex accepts it whatever spelling launched it, and so does Finisher.
    const exact = winget("Codex-x86_64-pc-windows-msvc.exe");
    expect(resolveCodeModeHost(given, "win32", undefined, exact)).toMatchObject({ path: "C:\\w\\codex-resources\\codex-code-mode-host.exe", layout: { packageDir: "C:\\w" } });
  });

  test("a_binary_the_os_cannot_canonicalize_has_no_package_as_in_codex", () => {
    // Opus re-check of e51cff141: where `GetFinalPathNameByHandleW` fails (some RAM-disk drivers),
    // Codex's `canonical_absolute_path` is `None`: no package, no manifest tested, the host beside
    // the binary as given. Never the given spelling's layout, whose resources host Codex never starts.
    const exe = "R:\\w\\codex.exe";
    const files = new Map<string, string>([
      [exe, ""],
      ["R:\\w\\codex-resources\\codex-code-mode-host.exe", ""],
      ["R:\\w\\codex-package.json", `{"layoutVersion":1,"entrypoint":"codex.exe","version":"1.0.0"}`],
    ]);
    const dirs = ["R:\\w", "R:\\w\\codex-resources"];
    const fs: HostFs = { isFile: (q) => files.has(q), isDir: (q) => dirs.includes(q), read: (q) => files.get(q), realpath: () => undefined, exists: (q) => files.has(q) || dirs.includes(q) };
    const r = resolveCodeModeHost(exe, "win32", undefined, fs);
    expect(r).toMatchObject({ path: "R:\\w\\codex-code-mode-host.exe", found: false, manifests: [] });
    expect(r.layout).toBeUndefined();
    expect(codexLayoutVerdict(exe, "win32", fs)).toEqual({ manifests: [] });
    // With the sibling there, it is what Codex starts.
    files.set("R:\\w\\codex-code-mode-host.exe", "");
    expect(resolveCodeModeHost(exe, "win32", undefined, fs)).toMatchObject({ path: "R:\\w\\codex-code-mode-host.exe", found: true });
  });

  test("a_manifest_codex_certainly_rejects_is_no_flat_layout", () => {
    // Codex's `metadata["layoutVersion"] == 1` is serde_json's `as_i64() == Some(1)` on the token's
    // own text, and its `entrypoint` must name the binary: Codex sees no package and starts the host
    // beside the binary, as Finisher resolves it; the present manifest is still a mismatch.
    const rejected: Record<string, string> = {
      '"1"': manifest('"1"'),
      "2": manifest("2"),
      "-1": manifest("-1"),
      "an integer beyond i64": manifest("10000000000000000000"),
      "no layoutVersion": `{"entrypoint":"codex.exe","version":"1.0.0"}`,
      "another entrypoint": `{"layoutVersion":1,"entrypoint":"other.exe","version":"1.0.0"}`,
      "not an object": "[1]",
      "invalid JSON": `${manifest("1")},`,
      "a byte order mark": `\uFEFF${manifest("1")}`,
    };
    for (const [why, text] of Object.entries(rejected)) {
      const t = twoHosts(text);
      const r = resolveCodeModeHost(t.codex, "win32", undefined, t.fs);
      expect(r, why).toMatchObject({ path: t.sibling, found: true });
      expect(r.layout, why).toBeUndefined();
      expect(r.manifestUncertain, why).toBeUndefined();
      const host = checkCodeModeHost(t.codex, { platform: "win32", fs: t.fs, isFile: t.fs.isFile });
      expect(host, why).toMatchObject({ path: t.sibling, manifestRejected: t.manifest });
      const e = thrown(() => checkCodeModeHostVersion(host, "1.0.0"));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch", at: t.sibling } });
    }
  });

  test("a_manifest_finisher_cannot_tell_codex_accepts_refuses_the_host_at_detection", () => {
    for (const [why, text] of Object.entries(uncertain)) {
      const t = twoHosts(text);
      expect(resolveCodeModeHost(t.codex, "win32", undefined, t.fs).manifestUncertain, why).toBe(t.manifest);
      // Neither the resource host nor the sibling: Codex may start either.
      const e = thrown(() => checkCodeModeHost(t.codex, { platform: "win32", fs: t.fs, isFile: t.fs.isFile }));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch" } });
      expect(e?.message, why).toContain(`cannot tell whether Codex accepts its package manifest ${t.manifest}`);
    }
  });

  test("a_manifest_that_becomes_one_finisher_cannot_tell_codex_accepts_is_refused_at_launch", () => {
    for (const [why, text] of Object.entries(uncertain)) {
      const t = twoHosts(manifest("1"));
      const host = checkCodeModeHost(t.codex, { platform: "win32", fs: t.fs, isFile: t.fs.isFile });
      expect(host, why).toMatchObject({ path: t.resources, manifest: t.manifest });
      // The fake paths have no identity to compare, so the recheck's later steps refuse them; what
      // matters here is that the plain manifest is not refused as uncertain.
      expect(thrown(() => recheckCodeModeHost(host, "win32", t.fs))?.message ?? "", why).not.toContain("cannot tell");
      t.files.set(t.manifest, text);
      const e = thrown(() => recheckCodeModeHost(host, "win32", t.fs));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: t.resources } });
      expect(e?.message, why).toContain(`its package manifest ${t.manifest} is now one Finisher cannot tell Codex accepts`);
    }
  });

  test("a_plain_manifest_codex_accepts_is_the_flat_layout", () => {
    const accepted: Record<string, string> = {
      "1": manifest("1"),
      "a surrogate pair": manifest("1", ',"note":"\\ud83d\\ude00"'),
      "64 levels of nesting": manifest("1", `,"deep":${deep(63)}`),
      "the same key in two objects": manifest("1", ',"a":{"note":1},"b":{"note":2},"note":[{"note":3}]'),
      "a dollar key of another name": manifest("1", ',"$schema":"x","serde_json":1'),
      // A scan that lost its place in a string would see a key here, or a duplicate.
      "escaped quotes and backslashes in a key and a value": manifest("1", ',"a\\"b\\\\":"c\\\\\\"d","a\\"c":"\\\\","e":"\\",\\"e\\":"'),
      "a serde_json name as an ordinary value": manifest("1", ',"note":"$serde_json::private::Number","list":["$serde_json::private::RawValue",{"k":"$serde_json"}]'),
      // serde_json with `arbitrary_precision` keeps an out-of-range number as its text.
      "a number beyond f64": manifest("1", ',"big":1e400'),
      "whitespace": ` {\n\t"layoutVersion" : 1 ,\r\n "entrypoint":"codex.exe", "version":"1.0.0" } `,
    };
    for (const [why, text] of Object.entries(accepted)) {
      const t = twoHosts(text);
      const host = checkCodeModeHost(t.codex, { platform: "win32", fs: t.fs, isFile: t.fs.isFile });
      expect(host, why).toMatchObject({ path: t.resources, manifest: t.manifest });
      expect(host.manifestRejected, why).toBeUndefined();
      expect(() => checkCodeModeHostVersion(host, "1.0.0"), why).not.toThrow();
    }
  });

  test("a_manifest_finisher_cannot_read_whole_is_uncertain_not_rejected", () => {
    // Codex review of 68bbd246b, 1: a read failure Codex need not share is no rejection (Codex may
    // read it and accept it, starting the resource host): uncertain, refused whatever the host.
    const at = (name: string, content?: string) => {
      const f = join(tmp, name);
      if (content !== undefined) writeFileSync(f, content);
      return f;
    };
    const big = at("big.json", manifest("1") + " ".repeat(MANIFEST_READ_CAP));
    expect(NODE_HOST_FS.read(big)).toEqual({ uncertain: `larger than ${MANIFEST_READ_CAP} bytes` });
    expect(NODE_HOST_FS.read(at("fits.json", manifest("1") + " ".repeat(MANIFEST_READ_CAP - manifest("1").length)))).toMatch(/^\{/);
    const cases: [string, string][] = [["larger than the cap", big]];
    if (!WIN && process.getuid?.() !== 0) {
      const locked = at("locked.json", manifest("1"));
      chmodSync(locked, 0o000);
      expect(NODE_HOST_FS.read(locked)).toEqual({ uncertain: "EACCES" });
      cases.push(["a permission error", locked]);
    }
    for (const [why, file] of cases) {
      const t = twoHosts("");
      const fs: HostFs = { ...t.fs, read: (p) => (p === t.manifest ? NODE_HOST_FS.read(file) : t.fs.read(p)) };
      expect(resolveCodeModeHost(t.codex, "win32", undefined, fs).manifestUncertain, why).toBe(t.manifest);
      const e = thrown(() => checkCodeModeHost(t.codex, { platform: "win32", fs, isFile: fs.isFile }));
      expect(e, why).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "codeModeHostMismatch" } });
      expect(e?.message, why).toContain(`cannot tell whether Codex accepts its package manifest ${t.manifest}`);
    }
    // Failures Codex's own read shares stay rejections: nothing there, a folder.
    mkdirSync(join(tmp, "folder.json"));
    for (const file of [join(tmp, "absent.json"), join(tmp, "folder.json")]) expect(NODE_HOST_FS.read(file), file).toBeUndefined();
    expect(wingetManifestVerdict({ uncertain: "EIO" }, "codex.exe")).toBe("uncertain");
    expect(wingetManifestVerdict(undefined, "codex.exe")).toBe("rejected");
  });

  test("a_manifest_that_turns_uncertain_before_the_child_homes_resolution_is_refused_at_the_exec", () => {
    // Codex review of 68bbd246b, 2: the exec's resolution with the child's CODEX_HOME names the same
    // path while the manifest that appeared since the evidence checks is one Codex may accept,
    // starting its resource host. The manifest is put there when the guard resolves the child's
    // home, between the two resolutions.
    const real = join(tmp, "sibling-host.exe");
    writeFileSync(real, "");
    const t = twoHosts("");
    t.files.delete(t.manifest);
    const home = "C:\\home";
    let inject: string | undefined;
    const fs: HostFs = {
      ...t.fs,
      isDir: (p) => p === home || t.fs.isDir(p),
      realpath: (p) => {
        if (p === home) {
          if (inject !== undefined) t.files.set(t.manifest, inject);
          return p;
        }
        return p === t.sibling ? real : t.fs.realpath(p);
      },
    };
    const checked = checkCodeModeHost(t.codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(checked).toMatchObject({ path: t.sibling, real });
    expect(checked.manifest).toBeUndefined();
    const child = { CODEX_HOME: home };
    expect(recheckCodeModeHost(checked, "win32", fs, child)).toBe(real);
    const refused = (text: string, expected: string) => {
      t.files.delete(t.manifest);
      inject = text;
      const e = thrown(() => recheckCodeModeHost(checked, "win32", fs, child));
      expect(e, text).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: t.sibling } });
      expect(e?.message, text).toContain(expected);
    };
    refused(manifest("1", ',"note":"\\ud800","note":"ok"'), `its package manifest ${t.manifest} is now one Finisher cannot tell Codex accepts`);
    refused(manifest("1"), "its codex's package is now C:\\w");
    inject = undefined;
    t.files.delete(t.manifest);
    expect(recheckCodeModeHost(checked, "win32", fs, child)).toBe(real);
  });

  test("a_rejected_manifest_that_appears_before_the_child_homes_resolution_is_refused_at_the_exec", () => {
    // Codex review of 05ec2424a: `{}` put at `C:\w\codex-package.json` between the resolutions is a
    // manifest Codex rejects, so both name the same package-less host, and the placement check looks
    // beside the host's target elsewhere; the evidence of the two resolutions differs all the same.
    const real = join(tmp, "elsewhere", "codex-code-mode-host.exe");
    mkdirSync(join(tmp, "elsewhere"), { recursive: true });
    writeFileSync(real, "");
    const t = twoHosts("");
    t.files.delete(t.manifest);
    const home = "C:\\home";
    let inject: string | undefined;
    const fs: HostFs = {
      ...t.fs,
      isDir: (p) => p === home || t.fs.isDir(p),
      realpath: (p) => {
        if (p === home) {
          if (inject !== undefined) t.files.set(t.manifest, inject);
          return p;
        }
        return p === t.sibling ? real : t.fs.realpath(p);
      },
    };
    const checked = checkCodeModeHost(t.codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(checked).toMatchObject({ path: t.sibling, real });
    expect(checked.manifest).toBeUndefined();
    const child = { CODEX_HOME: home };
    // Nothing changes: the launch goes ahead.
    expect(recheckCodeModeHost(checked, "win32", fs, child)).toBe(real);
    for (const text of ["{}", manifest("2"), manifest("1").replace("codex.exe", "other.exe")]) {
      t.files.delete(t.manifest);
      inject = text;
      const e = thrown(() => recheckCodeModeHost(checked, "win32", fs, child));
      expect(e, text).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: t.sibling } });
      expect(e?.message, text).toContain(`what Codex's resolver sees changed while Finisher checked it`);
    }
    inject = undefined;
    t.files.delete(t.manifest);
    expect(recheckCodeModeHost(checked, "win32", fs, child)).toBe(real);
  });

  test("the_manifest_reader_refuses_invalid_utf8_and_keeps_a_byte_order_mark", () => {
    // Codex reads bytes (`serde_json::from_slice`): invalid UTF-8 anywhere is a rejected manifest,
    // and a BOM is not whitespace to it.
    const bad = join(tmp, "bad.json");
    writeFileSync(bad, Buffer.concat([Buffer.from('{"layoutVersion":1,"entrypoint":"'), Buffer.from([0xff]), Buffer.from('"}')]));
    expect(NODE_HOST_FS.read(bad)).toBeUndefined();
    const bom = join(tmp, "bom.json");
    writeFileSync(bom, `\uFEFF${manifest("1")}`);
    expect(NODE_HOST_FS.read(bom)).toBe(`\uFEFF${manifest("1")}`);
  });
});
