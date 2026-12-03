// The evidence for Codex's code-mode host (#831, Codex review of fb9170507; spec 7 §4.6,
// `codex/host.ts`): the package manifest is granted at its own path only, never a link's target.
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { type CodexDetectDeps, detectCodex, invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { checkCodeModeHost, codeModeHostName, codexLaunchGuard } from "../src/agent/codex/host.ts";
import { type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";
import { openSessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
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
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: "/home/u", LANG: "C.UTF-8", CODEX_HOME: join(tmp, "codex-home") };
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
      const spawn = (packageManifest: string) => Effect.runPromiseExit(box.spawn(["/bin/true"], { cwd: box.workspace, stdio: "pipe", packageManifest }));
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

