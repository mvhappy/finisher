// A hook's environment on Windows (Decision 9 plus what libuv would otherwise add): libuv's
// `uv_spawn` copies `HOMEDRIVE`, `HOMEPATH`, `LOGONSERVER`, `PATH`, `SYSTEMDRIVE`, `SYSTEMROOT`,
// `TEMP`, `USERDOMAIN`, `USERNAME`, `USERPROFILE` and `WINDIR` from the server into a child's
// environment that lacks them, so the hook's environment names each of them itself.
import { expect } from "vitest";

/** The names a Windows hook has beyond Decision 9's (`PATH` and `TEMP` are among those). */
export const WINDOWS_HOOK_ENV = ["HOMEDRIVE", "HOMEPATH", "LOGONSERVER", "SYSTEMDRIVE", "SystemRoot", "USERDOMAIN", "USERNAME", "USERPROFILE", "WINDIR"] as const;

/** Their values: the home is the hook's private temp; nothing names the server's user. */
export function expectWindowsHookEnv(env: Readonly<Record<string, string>>): void {
  expect(env.USERPROFILE).toBe(env.HOME);
  // Seen through a session (a hook's reported context), every host path is `<path>` (#496): a
  // drive and its path are then scrubbed apart.
  const scrubbed = env.HOME === "<path>";
  const drive = (d: string | undefined) => /^[A-Za-z]:$/.test(d ?? "");
  if (scrubbed) expect({ HOMEDRIVE: drive(env.HOMEDRIVE), HOMEPATH: env.HOMEPATH }).toEqual({ HOMEDRIVE: true, HOMEPATH: "<path>" });
  else expect(`${env.HOMEDRIVE}${env.HOMEPATH}`).toBe(env.HOME);
  expect({ USERNAME: env.USERNAME, USERDOMAIN: env.USERDOMAIN, LOGONSERVER: env.LOGONSERVER }).toEqual({ USERNAME: "", USERDOMAIN: "", LOGONSERVER: "" });
  expect(env.WINDIR).toBe(env.SystemRoot);
  if (scrubbed) expect({ SYSTEMDRIVE: drive(env.SYSTEMDRIVE), SystemRoot: env.SystemRoot }).toEqual({ SYSTEMDRIVE: true, SystemRoot: "<path>" });
  else expect(env.SYSTEMDRIVE).toBe(env.SystemRoot!.slice(0, 2));
  const values = new Set(Object.values(env));
  for (const k of ["USERPROFILE", "USERNAME", "USERDOMAIN", "LOGONSERVER", "HOMEPATH"]) {
    const real = process.env[k];
    if (real !== undefined && real !== "") expect(values.has(real), `the server's ${k}`).toBe(false);
  }
}

/**
 * Names the OS sets in a hook process's own environment, which `finisherd` never passes (7F
 * Task 13 item 6): macOS's CoreFoundation sets `__CF_USER_TEXT_ENCODING` in every process that
 * loads it, Node at its start (`env -i node -e 'console.log(process.env)'` prints it), so the
 * Node fake hook reports it on macOS. `hook_env_passes_no_os_variable` proves `finisherd` does
 * not pass it with a program that does not load CoreFoundation (`/bin/sh`).
 */
export const OS_ADDED_HOOK_ENV: readonly string[] = process.platform === "darwin" ? ["__CF_USER_TEXT_ENCODING"] : [];

/** A hook's environment names, sorted, without `OS_ADDED_HOOK_ENV`. */
export const passedEnvNames = (env: Readonly<Record<string, string>>): string[] => Object.keys(env).filter((k) => !OS_ADDED_HOOK_ENV.includes(k)).sort();
