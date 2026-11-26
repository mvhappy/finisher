// The user's login `PATH` (owner answer O11, spec 7 §8.6.5; `sandbox/login-path.ts`): read from
// the user's own shell between markers, the interactive answer first, the plain login one when the
// interactive shell is slow, nothing when neither answers; each shell's group is killed after.
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { loginPathOnce, loginShell, mergePath, parseLoginPath, resolveLoginPath } from "../src/sandbox/login-path.ts";

const WIN = process.platform === "win32";
let tmp: string;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "login-path-"));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

/**
 * A stand-in login shell named `name`: it prints startup noise, prepends `/opt/<interactive|login>/bin`
 * to `PATH` and runs its `-c` script with `/bin/sh`; `hang` makes that kind of shell sleep instead
 * (its pid written to `<kind>.pid`).
 */
function fakeShell(name: string, hang: readonly ("interactive" | "login")[] = []): string {
  const sh = join(tmp, name);
  writeFileSync(
    sh,
    `#!/bin/sh
echo "startup noise"
kind=login
for a in "$@"; do [ "$a" = -i ] && kind=interactive; done
for last; do :; done
case " ${hang.join(" ")} " in *" $kind "*) echo $$ > "${tmp}/$kind.pid"; exec sleep 300;; esac
PATH="/opt/$kind/bin:$PATH"; export PATH
/bin/sh -c "$last"
echo "trailing noise"
`,
  );
  chmodSync(sh, 0o755);
  return sh;
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

describe.skipIf(WIN)("the login PATH", () => {
  test("the_interactive_login_shells_path_is_read_between_the_markers", async () => {
    const parent = { SHELL: fakeShell("zsh"), PATH: "/usr/bin:/bin" };
    expect(await resolveLoginPath({ parent })).toBe("/opt/interactive/bin:/usr/bin:/bin");
  });

  test("a_shell_without_an_interactive_mode_is_asked_as_a_login_shell", async () => {
    const parent = { SHELL: fakeShell("dash"), PATH: "/usr/bin:/bin" };
    expect(await resolveLoginPath({ parent })).toBe("/opt/login/bin:/usr/bin:/bin");
  });

  test("a_slow_interactive_shell_gives_way_to_the_login_shell_and_is_killed", async () => {
    const parent = { SHELL: fakeShell("bash", ["interactive"]), PATH: "/usr/bin:/bin" };
    const t0 = Date.now();
    expect(await resolveLoginPath({ parent, interactiveMs: 800 })).toBe("/opt/login/bin:/usr/bin:/bin");
    expect(Date.now() - t0).toBeLessThan(5_000);
    const pid = Number(readFileSync(join(tmp, "interactive.pid"), "utf8"));
    for (let n = 0; n < 50 && alive(pid); n++) await new Promise((r) => setTimeout(r, 20));
    expect(alive(pid)).toBe(false);
  });

  test("no_answer_leaves_finisherds_own_path", async () => {
    const parent = { SHELL: fakeShell("zsh", ["interactive", "login"]), PATH: "/usr/bin:/bin" };
    expect(await resolveLoginPath({ parent, interactiveMs: 300, loginMs: 300 })).toBeUndefined();
    for (const kind of ["interactive", "login"]) {
      const f = join(tmp, `${kind}.pid`);
      if (!existsSync(f)) continue;
      const pid = Number(readFileSync(f, "utf8"));
      for (let n = 0; n < 50 && alive(pid); n++) await new Promise((r) => setTimeout(r, 20));
      expect(alive(pid), kind).toBe(false);
    }
    // A shell that does not exist: the account's own shell is asked instead (`loginShell`).
    expect(loginShell({ SHELL: join(tmp, "missing") })).toBe(userInfo().shell ?? "/bin/sh");
    expect(loginShell({ SHELL: "zsh" })).not.toBe("zsh");
  });

  test("windows_has_no_login_path", async () => {
    expect(await resolveLoginPath({ platform: "win32", parent: { SHELL: fakeShell("zsh") } })).toBeUndefined();
  });

  test("it_is_read_once_per_server", async () => {
    const sh = fakeShell("zsh");
    const once = loginPathOnce({ parent: { SHELL: sh, PATH: "/bin" } });
    expect(await once()).toBe("/opt/interactive/bin:/bin");
    writeFileSync(sh, "#!/bin/sh\nexit 1\n");
    expect(await once()).toBe("/opt/interactive/bin:/bin");
  });
});

describe("the login PATH's parse and merge", () => {
  test("only_absolute_entries_between_the_first_two_markers_count", () => {
    const m = "__M__";
    expect(parseLoginPath(`noise${m}/a/bin:rel/bin::/b:/a/bin\n${m}more${m}`, m)).toBe("/a/bin:/b");
    expect(parseLoginPath(`${m}/a/bin`, m)).toBeUndefined();
    expect(parseLoginPath(`${m}rel:.${m}`, m)).toBeUndefined();
  });

  test("the_login_path_comes_first_then_finisherds_own_entries_it_lacks", () => {
    expect(mergePath("/h/.local/bin:/usr/bin", "/usr/bin:/opt/own/bin:")).toBe("/h/.local/bin:/usr/bin:/opt/own/bin");
    expect(mergePath(undefined, "/usr/bin")).toBe("/usr/bin");
    expect(mergePath(undefined, undefined)).toBeUndefined();
  });
});
