// `finisherd sandbox network status|install|uninstall` (#441): Finisher's no-network firewall
// filter on Windows (`fin-sandbox-exec --network`, `crates/fin-sandbox/src/windows/wfp.rs`). A
// container without `internetClient` carries the `finisher-no-network` capability, and the
// filter blocks every outbound connection of such a container, so it cannot tell an open port
// of this computer from a closed one. Adding or removing the filter needs an administrator:
// `install` and `uninstall` run the launcher through the Windows administrator prompt (UAC),
// with the person at this terminal; nothing bypasses it. The sub-project 9 installer runs
// `install` as one of its steps. `status` runs without elevation and needs no server.
import { spawnSync } from "node:child_process";
import { resolveSandboxExecPath } from "../../sandbox/exec.ts";
import { consoleError } from "../client.ts";
import { ask, proceed, requireTty } from "../confirm.ts";
import { has, onlyFlags, usage } from "../format.ts";
import type { CommandContext } from "./context.ts";

/** One run of a program: its exit status and output. */
export interface Ran {
  readonly status: number | null;
  readonly stdout: string;
  readonly stderr: string;
}

export interface SandboxDeps {
  readonly platform: NodeJS.Platform;
  readonly launcher: () => string;
  /** `timeout`: none for the elevated run, which waits on the person at the prompt. */
  readonly run: (file: string, args: ReadonlyArray<string>, timeout?: number) => Ran;
}

const DEFAULT_DEPS: SandboxDeps = {
  platform: process.platform,
  launcher: () => resolveSandboxExecPath(),
  run: (file, args, timeout = 120_000) => {
    const r = spawnSync(file, args, { encoding: "utf8", windowsHide: true, ...(timeout > 0 ? { timeout } : {}) });
    return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? (r.error?.message ?? "") };
  },
};

/** `{installed}` from the launcher's `--network status`, or the reason it could not say. */
function readStatus(deps: SandboxDeps): { installed: boolean } | { error: string } {
  const r = deps.run(deps.launcher(), ["--network", "status"]);
  try {
    const v = JSON.parse(r.stdout.trim().split("\n").at(-1) ?? "") as { installed?: unknown; error?: unknown };
    if (typeof v.installed === "boolean") return { installed: v.installed };
    return { error: typeof v.error === "string" ? v.error : `exit ${r.status}` };
  } catch {
    return { error: (r.stderr || r.stdout || `exit ${r.status}`).trim() };
  }
}

/** A PowerShell single-quoted string of `s`. */
const quoted = (s: string): string => `'${s.replaceAll("'", "''")}'`;

/** `ERROR_CANCELLED`: the script's exit when the administrator prompt was declined (or failed to open). */
export const UAC_DECLINED = 1223;

/**
 * The PowerShell that runs the launcher's `--network <op>` elevated and exits with its code, or
 * with `UAC_DECLINED` when `Start-Process` failed (a declined prompt), in any display language.
 */
export function elevatedScript(launcher: string, op: "install" | "uninstall"): string {
  return `try { $p = Start-Process -FilePath ${quoted(launcher)} -ArgumentList '--network','${op}' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ErrorAction Stop } catch { exit ${UAC_DECLINED} }; exit $p.ExitCode`;
}

export async function sandbox(ctx: CommandContext, deps: SandboxDeps = DEFAULT_DEPS): Promise<number> {
  const [area, op, ...rest] = ctx.args.words;
  if (area !== "network" || rest.length > 0) usage("sandbox network status|install|uninstall");
  onlyFlags(ctx.args, "sandbox network", op === "status" ? ["json"] : []);
  if (deps.platform !== "win32") {
    throw consoleError("SANDBOX_UNAVAILABLE", "the no-network firewall filter is Windows only", { os: deps.platform }, "Nothing to do on this operating system.");
  }
  if (op === "status") {
    const s = readStatus(deps);
    if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(s));
    else if ("error" in s) ctx.output.out(`The no-network filter's state cannot be read: ${s.error}`);
    else ctx.output.out(s.installed ? "The no-network filter is installed." : "The no-network filter is not installed: run `finisherd sandbox network install`.");
    return 0;
  }
  if (op !== "install" && op !== "uninstall") usage("sandbox network status|install|uninstall");
  requireTty(ctx.prompt, `sandbox network ${op}`);
  const what =
    op === "install"
      ? "This adds Finisher's no-network firewall filter: sandboxed hooks, workers and plugins can no longer tell which ports of this computer are open. Windows asks for an administrator's approval next."
      : "This removes Finisher's no-network firewall filter: sandboxed hooks, workers and plugins could again tell which ports of this computer are open. Windows asks for an administrator's approval next.";
  await ask(ctx.prompt, what, proceed, `sandbox.network.${op}`);
  const r = deps.run("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", elevatedScript(deps.launcher(), op)], 0);
  if (r.status === UAC_DECLINED) {
    throw consoleError("CONFIRMATION_REQUIRED", "the administrator prompt was declined, so nothing was changed", { reason: "uacDeclined" });
  }
  const s = readStatus(deps);
  const want = op === "install";
  if (r.status !== 0 || "error" in s || s.installed !== want) {
    throw consoleError(
      "SANDBOX_UNAVAILABLE",
      `the no-network filter could not be ${want ? "installed" : "removed"}`,
      { exit: r.status, ...("error" in s ? { status: s.error } : { installed: s.installed }), stderr: r.stderr.trim().slice(0, 500) },
      "Run the command again and approve the administrator prompt.",
    );
  }
  ctx.output.out(want ? "The no-network filter is installed." : "The no-network filter is removed.");
  return 0;
}
