// The Windows registry's `Path` (#874): what a new terminal's `PATH` is on Windows, which has no
// login shell, so Claude Code's lookup (`agent/claude/locate.ts`) searches it first, as the login
// shell's `PATH` on POSIX (`login-path.ts`). Read through this Windows's own PowerShell
// (`%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`, never one found on `PATH`),
// without a profile, hidden, within `REGISTRY_TIMEOUT_MS`; a failure is no answer. The Machine
// value comes first, then the User value, as Windows builds a new process's `PATH`;
// `[Environment]::GetEnvironmentVariable` expands their `%VAR%` references.
import { execFile } from "node:child_process";
import { win32 } from "node:path";

/** How long PowerShell may take to read the registry's `Path`. */
export const REGISTRY_TIMEOUT_MS = 10_000;

/** PowerShell's two lines (Machine, then User `Path`) as one `;` list; blanks and repeats dropped. */
export function registryPathOf(out: string): string | undefined {
  const entries = out
    .split(/\r?\n/)
    .flatMap((l) => l.split(";"))
    .map((e) => e.trim())
    .filter((e) => e !== "");
  return entries.length === 0 ? undefined : [...new Set(entries)].join(";");
}

/** The registry's Machine and User `Path`, expanded, through this Windows's own PowerShell. */
export function readRegistryPath(env: NodeJS.ProcessEnv = process.env): Promise<string | undefined> {
  const ps = win32.join(env.SystemRoot ?? env.windir ?? "C:\\Windows", "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const script = "[Environment]::GetEnvironmentVariable('Path','Machine'); [Environment]::GetEnvironmentVariable('Path','User')";
  return new Promise((resolve) => {
    try {
      execFile(ps, ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script], { timeout: REGISTRY_TIMEOUT_MS, windowsHide: true, maxBuffer: 1 << 20 }, (err, stdout) =>
        resolve(err === null ? registryPathOf(String(stdout)) : undefined),
      );
    } catch {
      resolve(undefined);
    }
  });
}
