// `finisherd sandbox network status|install|uninstall` (#441), against a fake launcher and a
// fake PowerShell: install and uninstall ask the person first and run the launcher through the
// Windows administrator prompt (`Start-Process -Verb RunAs`), then read the state back.
import { describe, expect, test } from "vitest";
import { elevatedScript, type Ran, sandbox, type SandboxDeps, UAC_DECLINED } from "../src/console/commands/sandbox.ts";
import type { CommandContext } from "../src/console/commands/context.ts";
import { ConsoleError } from "../src/console/client.ts";
import type { Prompt } from "../src/console/prompt.ts";

const LAUNCHER = "C:\\Program Files\\Finisher\\fin-sandbox-exec.exe";

/** A fake host: the filter's state, and every program run. */
function host(installed: boolean, elevated: (op: string) => Ran = () => ({ status: 0, stdout: "", stderr: "" })) {
  const runs: Array<{ file: string; args: ReadonlyArray<string>; timeout?: number }> = [];
  let state = installed;
  const deps: SandboxDeps = {
    platform: "win32",
    launcher: () => LAUNCHER,
    run: (file, args, timeout) => {
      runs.push(timeout === undefined ? { file, args } : { file, args, timeout });
      if (file === LAUNCHER) return { status: 0, stdout: `${JSON.stringify({ installed: state })}\n`, stderr: "" };
      const op = args.at(-1)!.includes("'install'") ? "install" : "uninstall";
      const r = elevated(op);
      if (r.status === 0) state = op === "install";
      return r;
    },
  };
  return { deps, runs };
}

function ctx(words: string[], answers: string[] = [], flags: Record<string, string[]> = {}, interactive = true) {
  const out: string[] = [];
  const shown: string[] = [];
  const prompt: Prompt = { isInteractive: () => interactive, show: (t) => void shown.push(t), ask: async (q) => (shown.push(q), answers.shift() ?? "") } as Prompt;
  const c = {
    args: { words, flags: new Map(Object.entries(flags)) },
    serverData: "unused",
    prompt,
    output: { out: (t: string) => void out.push(t), err: (t: string) => void out.push(t) },
    connect: () => Promise.reject(new Error("no server needed")),
  } as unknown as CommandContext;
  return { c, out, shown };
}

const failure = async (p: Promise<unknown>) => {
  try {
    await p;
  } catch (e) {
    if (e instanceof ConsoleError) return e.error;
    throw e;
  }
  throw new Error("expected a failure");
};

describe("finisherd sandbox network", () => {
  test("status reads the launcher without elevation and needs no server", async () => {
    const h = host(false);
    const { c, out } = ctx(["network", "status"], [], { json: [""] });
    expect(await sandbox(c, h.deps)).toBe(0);
    expect(out).toEqual(['{"installed":false}']);
    expect(h.runs).toEqual([{ file: LAUNCHER, args: ["--network", "status"] }]);
  });

  test("install asks, runs the launcher through the administrator prompt, then checks", async () => {
    const h = host(false);
    const { c, out, shown } = ctx(["network", "install"], ["y"]);
    expect(await sandbox(c, h.deps)).toBe(0);
    expect(shown.join("\n")).toContain("administrator's approval");
    expect(h.runs[0]).toEqual({ file: "powershell.exe", args: ["-NoProfile", "-NonInteractive", "-Command", elevatedScript(LAUNCHER, "install")], timeout: 0 });
    expect(h.runs[0]!.args.at(-1)).toContain("-Verb RunAs");
    expect(h.runs[1]).toEqual({ file: LAUNCHER, args: ["--network", "status"] });
    expect(out).toEqual(["The no-network filter is installed."]);
  });

  test("a declined administrator prompt or answer changes nothing", async () => {
    const declined = host(false, () => ({ status: UAC_DECLINED, stdout: "", stderr: "" }));
    expect(await failure(sandbox(ctx(["network", "install"], ["y"]).c, declined.deps))).toMatchObject({ code: "CONFIRMATION_REQUIRED", details: { reason: "uacDeclined" } });
    const no = host(false);
    expect(await failure(sandbox(ctx(["network", "install"], ["n"]).c, no.deps))).toMatchObject({ code: "CONFIRMATION_REQUIRED" });
    expect(no.runs).toEqual([]);
  });

  test("install and uninstall need a person at a terminal", async () => {
    const h = host(true);
    expect(await failure(sandbox(ctx(["network", "uninstall"], [], {}, false).c, h.deps))).toMatchObject({ code: "CONSOLE_NEEDS_TTY" });
    expect(h.runs).toEqual([]);
  });

  test("a filter still missing after the elevated run is a failure", async () => {
    const h = host(false, () => ({ status: 1, stdout: "", stderr: "" }));
    expect(await failure(sandbox(ctx(["network", "install"], ["y"]).c, h.deps))).toMatchObject({ code: "SANDBOX_UNAVAILABLE", details: { exit: 1, installed: false } });
  });

  test("off Windows there is nothing to do", async () => {
    const h = { ...host(false).deps, platform: "linux" as const };
    expect(await failure(sandbox(ctx(["network", "status"]).c, h))).toMatchObject({ code: "SANDBOX_UNAVAILABLE", details: { os: "linux" } });
  });

  test("the launcher's path is quoted for PowerShell", () => {
    expect(elevatedScript("C:\\it's\\fin-sandbox-exec.exe", "uninstall")).toBe(
      "try { $p = Start-Process -FilePath 'C:\\it''s\\fin-sandbox-exec.exe' -ArgumentList '--network','uninstall' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ErrorAction Stop } catch { exit 1223 }; exit $p.ExitCode",
    );
  });
});
