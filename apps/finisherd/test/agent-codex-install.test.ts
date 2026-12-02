// What a Codex process reads of its install, and the refusal when the agent profile denies it
// (`codex/install.ts`; #874, lane B's #831 review): Codex's standalone installer keeps its release
// in the Codex home (`~/.codex`, a denied path), where only the binary file is granted.
import { finError } from "../src/errors.ts";
import { describe, expect, test } from "vitest";
import { binaryDeniedRefusal, codexInstallRead, deniedGrantHolding } from "../src/agent/codex/install.ts";
import { type CodexHost, hostDeniedRefusal } from "../src/agent/codex/host.ts";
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
