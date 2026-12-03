// What a Codex process reads of its install, and the refusal when the agent profile denies it
// (`codex/install.ts`; #874, lane B's #831 review): Codex's standalone installer keeps its release
// in the Codex home (`~/.codex`, a denied path), where only the binary file is granted.
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { finError } from "../src/errors.ts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { binaryDeniedRefusal, codexInstallRead, deniedGrantHolding } from "../src/agent/codex/install.ts";
import { checkCodeModeHost, type CodexHost, codexLaunchGuard, hostDeniedRefusal, resolveCodeModeHost } from "../src/agent/codex/host.ts";
import { checkInput } from "../src/agent/sandbox-input.ts";
import type { AgentInput } from "@finisher/core-types";

const HOME = "/Users/u";
const STANDALONE = `${HOME}/.codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/bin/codex`;

describe("codexInstallRead", () => {
  test("a standalone release in the Codex home is read as its one file", () => {
    for (const platform of ["darwin", "linux"] as const) expect(codexInstallRead(STANDALONE, platform, { dev: false, home: HOME })).toEqual([STANDALONE]);
  });

  test("an npm layout inside the Codex home is read as its one file, never the folder", () => {
    const inHome = `${HOME}/.codex/npm/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex`;
    expect(codexInstallRead(inHome, "darwin", { dev: false, home: HOME })).toEqual([inHome]);
    // A test-hooks stand-in there too: its folder is never granted inside the Codex home.
    const fake = `${HOME}/.codex/bin/codex`;
    expect(codexInstallRead(fake, "darwin", { dev: true, home: HOME })).toEqual([fake]);
  });

  test("an npm layout elsewhere keeps its triple folder (rg beside codex)", () => {
    const npm = "/opt/homebrew/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex";
    expect(codexInstallRead(npm, "darwin", { dev: false, home: HOME })).toEqual(["/opt/homebrew/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin"]);
  });

  test("a folder named like the Codex home but beside it is not inside it", () => {
    const beside = `${HOME}/.codex-tools/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex`;
    expect(codexInstallRead(beside, "darwin", { dev: false, home: HOME })).toEqual([`${HOME}/.codex-tools/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin`]);
  });
});

describe("binaryDeniedRefusal", () => {
  const denied = (real: string, root: string) => finError("SANDBOX_UNAVAILABLE", "the agent policy was refused", { profile: "agent", need: `toolchains: ${real} is inside the denied path ${root}` } as never);

  test("the profile's refusal of the binary's grant is binaryDenied, with the path and the fix", () => {
    const real = "C:\\Users\\u\\.codex\\packages\\standalone\\releases\\0.167.0-x86_64-pc-windows-msvc\\bin\\codex.exe";
    const e = binaryDeniedRefusal(denied(real, "C:\\Users\\u\\.codex"), real, "C:\\Users\\u\\.local\\bin\\codex.exe");
    expect(e.code).toBe("PROVIDER_UNAVAILABLE");
    expect(e.details).toEqual({ harness: "codex", reason: "binaryDenied", at: "C:\\Users\\u\\.local\\bin\\codex.exe" });
    expect(e.message).toContain(real);
    expect(e.message).toContain("inside C:\\Users\\u\\.codex");
    expect(e.fix).toContain("install Codex outside C:\\Users\\u\\.codex");
    expect(e.fix).toContain("agents.codex.path");
  });

  test("an npm layout's triple folder refused in a denied path is binaryDenied too", () => {
    const triple = `${HOME}/.config/gcloud/node/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin`;
    const e = binaryDeniedRefusal(denied(triple, `${HOME}/.config/gcloud`), `${triple}/bin/codex`);
    expect(e.code).toBe("PROVIDER_UNAVAILABLE");
    expect(e.details).toEqual({ harness: "codex", reason: "binaryDenied", at: `${triple}/bin/codex` });
    expect(e.message).toContain(`lies in ${triple}, inside ${HOME}/.config/gcloud`);
    // A folder beside the binary's (a sibling package) is another refusal.
    const other = denied(`${triple}-other`, `${HOME}/.config/gcloud`);
    expect(binaryDeniedRefusal(other, `${triple}/bin/codex`)).toBe(other);
  });

  test("any other refusal, or another path's, is passed on as it is", () => {
    const other = denied("/opt/x/node", "/Users/u/.ssh");
    expect(binaryDeniedRefusal(other, STANDALONE)).toBe(other);
    const unrelated = finError("SANDBOX_UNAVAILABLE", "no Seatbelt", { profile: "agent", need: "Seatbelt" } as never);
    expect(binaryDeniedRefusal(unrelated, STANDALONE)).toBe(unrelated);
    const internal = finError("INTERNAL", "boom", {} as never);
    expect(binaryDeniedRefusal(internal, STANDALONE)).toBe(internal);
  });
});

// End to end through the agent profile (`checkInput`: the native builder a launched spawn runs
// before it starts, as `sandbox.ts` does with the spawn's `extraRead`).
describe.skipIf(process.platform === "win32")("an npm-layout Codex in a denied path", () => {
  test("its grant is refused by the profile and reported as binaryDenied", () => {
    const bin = `${HOME}/.config/gcloud/node/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex`;
    const input: AgentInput = {
      sessionId: "s1",
      mode: "draft",
      harness: "codex",
      projectDir: "/r/p",
      workspaceDir: "/r/p/workspace/s1",
      sessionDir: "/r/data/agents/s1",
      serverData: "/r/data",
      home: HOME,
      program: bin,
      toolchains: codexInstallRead(bin, process.platform, { dev: false, home: HOME }),
    };
    let caught: unknown;
    try {
      checkInput(input, process.platform);
    } catch (e) {
      caught = e;
    }
    expect((caught as { code?: string } | undefined)?.code).toBe("SANDBOX_UNAVAILABLE");
    const e = binaryDeniedRefusal(caught as never, bin);
    expect(e.code).toBe("PROVIDER_UNAVAILABLE");
    expect(e.details).toEqual({ harness: "codex", reason: "binaryDenied", at: bin });
    expect(e.fix).toContain(`install Codex outside ${HOME}/.config/gcloud`);
  });
});

// One matcher for both refusals of a Codex spawn (#831 at the #874 merge): the binary's and the
// code-mode host's, so a session's spawn maps a profile refusal through both in turn (`adapter.ts`).
describe("deniedGrantHolding: the binary's and the host's refusals share it", () => {
  const triple = `${HOME}/.config/gcloud/node/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin`;
  const denied = (grant: string, root: string, field = "toolchains") => finError("SANDBOX_UNAVAILABLE", "the agent policy was refused", { profile: "agent", need: `${field}: ${grant} is inside the denied path ${root}` } as never);
  const host: CodexHost = { path: `${triple}/bin/codex-code-mode-host`, real: `${triple}/bin/codex-code-mode-host`, trusted: true, codex: `${triple}/bin/codex` };
  const session = (e: ReturnType<typeof denied>) => hostDeniedRefusal(binaryDeniedRefusal(e, host.codex, host.codex, "darwin"), host, "darwin");

  test("a held path or a folder above it, component by component, in any field", () => {
    expect(deniedGrantHolding(denied(triple, `${HOME}/.config/gcloud`), host.real, "darwin")).toEqual({ grant: triple, root: `${HOME}/.config/gcloud` });
    expect(deniedGrantHolding(denied(`${triple}/`, `${HOME}/.config/gcloud`, "cliHome"), host.real, "darwin")?.grant).toBe(`${triple}/`);
    expect(deniedGrantHolding(denied(host.real, `${HOME}/.config/gcloud`), host.real, "darwin")?.grant).toBe(host.real);
    for (const other of [`${triple}-other`, `${triple}/bin/codex`, `${host.real}/x`]) expect(deniedGrantHolding(denied(other, `${HOME}/.config/gcloud`), host.real, "darwin"), other).toBeUndefined();
    expect(deniedGrantHolding(finError("SANDBOX_UNAVAILABLE", "no Seatbelt", { need: "Seatbelt" } as never), host.real)).toBeUndefined();
    // A drive-letter path is compared as Windows', whatever the server's OS.
    expect(deniedGrantHolding(denied("C:\\Users\\u\\.codex", "C:\\Users\\u\\.codex"), "C:\\Users\\u\\.codex\\bin\\codex.exe")?.root).toBe("C:\\Users\\u\\.codex");
  });

  test("a session's spawn: the folder holding both is the binary's refusal, the host's file alone the host's", () => {
    expect(session(denied(triple, `${HOME}/.config/gcloud`)).details).toMatchObject({ reason: "binaryDenied" });
    expect(session(denied(host.real, `${HOME}/.config/gcloud`)).details).toMatchObject({ reason: "codeModeHostDenied", at: host.path });
    const other = denied("/opt/x", `${HOME}/.ssh`);
    expect(session(other)).toBe(other);
  });
});

// #831 on #874's hole: Codex's standalone installer keeps its code-mode host in `~/.codex` too
// (`<release>/codex-resources/codex-code-mode-host`). Once detection checked it (trust and
// identity, `host.ts`), a session's spawn names it as its `helper`, and the profile grants it as
// one more file of the denied home; nothing else there.
describe.skipIf(process.platform === "win32")("a standalone Codex's code-mode host in the denied ~/.codex (#831)", () => {
  let root: string;
  let home: string;
  let bin: string;
  let hostFile: string;
  beforeEach(() => {
    root = realpathSync(mkdtempSync(join(tmpdir(), "codex-standalone-")));
    home = join(root, "home");
    const release = join(home, ".codex", "packages", "standalone", "releases", "0.167.0-x86_64-unknown-linux-musl");
    for (const d of ["bin", "codex-resources"]) mkdirSync(join(release, d), { recursive: true, mode: 0o755 });
    writeFileSync(join(release, "codex-package.json"), JSON.stringify({ layoutVersion: 1, version: "0.167.0" }));
    bin = join(release, "bin", "codex");
    hostFile = join(release, "codex-resources", "codex-code-mode-host");
    for (const f of [bin, hostFile]) writeFileSync(f, "", { mode: 0o755 });
    writeFileSync(join(home, ".codex", "auth.json"), "{}", { mode: 0o600 });
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  /** A session on another Codex home: `~/.codex` stays denied. */
  const input = (o: { toolchains: string[]; helper?: string | undefined; packageManifest?: string | undefined }): AgentInput => ({
    sessionId: "s1",
    mode: "draft",
    harness: "codex",
    projectDir: join(root, "p"),
    workspaceDir: join(root, "p", "workspace", "s1"),
    sessionDir: join(root, "data", "agents", "s1"),
    serverData: join(root, "data"),
    home,
    cliHome: [join(root, "codex-home")],
    program: bin,
    toolchains: o.toolchains,
    ...(o.helper === undefined ? {} : { helper: o.helper }),
    ...(o.packageManifest === undefined ? {} : { packageManifest: o.packageManifest }),
  });
  const refusal = (i: AgentInput) => {
    try {
      checkInput(i, process.platform);
    } catch (e) {
      return e as ReturnType<typeof finError>;
    }
    return undefined;
  };
  const checked = () => checkCodeModeHost(bin, { platform: process.platform, codexHome: join(root, "codex-home") });

  test("it resolves, passes the trust check, and is admitted as the spawn's helper, with its package manifest", () => {
    expect(resolveCodeModeHost(bin, process.platform, join(root, "codex-home"))).toMatchObject({ path: hostFile, found: true });
    const host = checked();
    expect(host).toMatchObject({ path: hostFile, real: hostFile, trusted: true });
    const guard = codexLaunchGuard({ real: bin, host }, process.platform, { starts: true });
    // Codex's resolver tests the package's manifest to find the host in `codex-resources`: granted
    // with it, as `packageManifest` only, never in `extraRead` (Codex review of fb9170507).
    const manifest = join(dirname(dirname(bin)), "codex-package.json");
    expect(guard).toEqual({ beforeExec: expect.any(Function), extraRead: [hostFile], helper: hostFile, packageManifest: manifest });
    // The probe starts no host: no grant, no helper, no manifest.
    expect(codexLaunchGuard({ real: bin, host }, process.platform, { starts: false })).toEqual({ beforeExec: expect.any(Function), extraRead: [] });
    expect(refusal(input({ toolchains: [...codexInstallRead(bin, process.platform, { dev: false, home }), ...guard.extraRead], helper: guard.helper, packageManifest: guard.packageManifest }))).toBeUndefined();
    // Without `packageManifest` there is no package, so Codex would not look in `codex-resources`: refused.
    expect(String((refusal(input({ toolchains: [bin, ...guard.extraRead], helper: guard.helper }))?.details as { need?: unknown }).need)).toContain(`${hostFile} is inside the denied path`);
    // The manifest as a toolchain too: refused.
    expect(String((refusal(input({ toolchains: [bin, ...guard.extraRead, manifest], helper: guard.helper, packageManifest: manifest }))?.details as { need?: unknown }).need)).toContain("not a toolchain");
  });

  test("another file beside it is still refused: auth.json, as a toolchain or named as the helper", () => {
    const auth = join(home, ".codex", "auth.json");
    const host = checked();
    for (const i of [input({ toolchains: [bin, host.real, auth], helper: host.real, packageManifest: host.manifest }), input({ toolchains: [bin, auth], helper: auth })]) {
      const e = refusal(i);
      expect(e?.code, JSON.stringify(i.helper)).toBe("SANDBOX_UNAVAILABLE");
      expect(String((e?.details as { need?: unknown }).need), JSON.stringify(i.helper)).toMatch(/auth\.json is inside the denied path|^helper: /);
    }
    // Without the helper the host's grant is refused, and reported as the host's.
    const e = refusal(input({ toolchains: [bin, host.real] }));
    expect(e).toBeDefined();
    expect(hostDeniedRefusal(e!, host, process.platform).details).toMatchObject({ reason: "codeModeHostDenied", at: hostFile });
  });

  test("a host that fails the trust check is refused before any grant", () => {
    chmodSync(hostFile, 0o777);
    expect(() => checked()).toThrow(expect.objectContaining({ code: "PROVIDER_UNAVAILABLE", details: expect.objectContaining({ reason: "codeModeHostUntrusted", at: hostFile }) }));
    // Detection's `trust` seam, the same answer.
    chmodSync(hostFile, 0o755);
    expect(() => checkCodeModeHost(bin, { platform: process.platform, codexHome: join(root, "codex-home"), trust: () => "writable by others" })).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "codeModeHostUntrusted" }) }));
  });
});
