// The user's login `PATH` (owner answer O11, spec 7 §8.6.5; `sandbox/login-path.ts`): read from
// the user's own shell between markers, the interactive answer first, the plain login one when the
// interactive shell is slow, nothing when neither answers; each shell's group is killed after. A
// failed read is not kept: it is tried again after a backoff and warns `LOGIN_PATH_UNREAD` meanwhile.
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import type { SandboxStatus } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { agentWarnings } from "../src/agent/warnings.ts";
import { LOGIN_RETRY_MAX_MS, LOGIN_RETRY_MIN_MS, loginPathResolver, loginPathWarning, loginShell, mergePath, parseLoginEnv, parseLoginFiles, parseLoginPath, secretFilesOf, pushLoginPathWarningSource, resolveLoginEnv, resolveLoginPath } from "../src/sandbox/login-path.ts";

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
function fakeShell(name: string, hang: readonly ("interactive" | "login")[] = [], extra = ""): string {
  const sh = join(tmp, name);
  writeFileSync(
    sh,
    `#!/bin/sh
echo "startup noise"
${extra}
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

/** `/proc/<pid>/stat`'s state letter and parent pid (Linux), else `undefined`. */
function procState(pid: number): { state: string; ppid: number } | undefined {
  try {
    const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
    const [state = "", ppid = "0"] = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    return { state, ppid: Number(ppid) };
  } catch {
    return undefined;
  }
}

/**
 * Whether `pid` still runs. A zombie has exited: only its reaping is left, and an orphan goes to
 * the nearest subreaper ancestor (a full land-check run has one that reaps late or never), where
 * `kill(pid, 0)` still answers. So on Linux a zombie counts as gone.
 */
function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
  } catch {
    return false;
  }
  if (process.platform !== "linux") return true;
  const s = procState(pid);
  return s !== undefined && s.state !== "Z" && s.state !== "X";
}

/** What a failed death wait reports: the process's state and parent. */
const why = (pid: number, kind: string) => `${kind}: pid ${pid} ${JSON.stringify(procState(pid) ?? "gone")}`;

/** Absolute latency budgets hold only on a quiet machine (`FIN_STRICT_TIMING=1`, the repository pattern). */
const STRICT = process.env.FIN_STRICT_TIMING === "1";

/**
 * Waits until `cond` holds, polling; false when it still fails after `ms`. A killed process is
 * reaped asynchronously, and later under load (a zombie still answers `kill(pid, 0)`), so a
 * test waits for the death instead of looking once. The 30 s bound is far under the stand-ins'
 * 300 s sleep, so a shell nobody killed still fails the wait.
 */
async function until(cond: () => boolean, ms = 30_000): Promise<boolean> {
  const end = Date.now() + ms;
  while (!cond()) {
    if (Date.now() > end) return false;
    await new Promise((r) => setTimeout(r, 20));
  }
  return true;
}

/** `pid` is gone within `until`'s bound. */
const gone = (pid: number) => until(() => !alive(pid));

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
    expect(await gone(pid), why(pid, "shell")).toBe(true);
  });

  test("no_answer_leaves_finisherds_own_path", async () => {
    const parent = { SHELL: fakeShell("zsh", ["interactive", "login"]), PATH: "/usr/bin:/bin" };
    expect(await resolveLoginPath({ parent, interactiveMs: 300, loginMs: 300 })).toBeUndefined();
    for (const kind of ["interactive", "login"]) {
      const f = join(tmp, `${kind}.pid`);
      if (!existsSync(f)) continue;
      const pid = Number(readFileSync(f, "utf8"));
      expect(await gone(pid), why(pid, kind)).toBe(true);
    }
    // A shell that does not exist: the account's own shell is asked instead (`loginShell`).
    expect(loginShell({ SHELL: join(tmp, "missing") })).toBe(userInfo().shell ?? "/bin/sh");
    expect(loginShell({ SHELL: "zsh" })).not.toBe("zsh");
  });

  test("windows_has_no_login_path", async () => {
    expect(await resolveLoginPath({ platform: "win32", parent: { SHELL: fakeShell("zsh") } })).toBeUndefined();
  });

  test("an_answer_is_read_once_per_server", async () => {
    const sh = fakeShell("zsh");
    const once = loginPathResolver({ parent: { SHELL: sh, PATH: "/bin" } });
    expect(await once()).toBe("/opt/interactive/bin:/bin");
    writeFileSync(sh, "#!/bin/sh\nexit 1\n");
    expect(await once()).toBe("/opt/interactive/bin:/bin");
    expect(once.warning()).toBeUndefined();
  });

  test("a_grandchild_a_startup_file_left_running_goes_with_its_shell", async () => {
    // A startup file that starts a daemon in the background, as an agent or a prompt helper does.
    const parent = { SHELL: fakeShell("dash", [], `sleep 300 & echo $! > "${tmp}/grandchild.pid"`), PATH: "/usr/bin:/bin" };
    expect(await resolveLoginPath({ parent })).toBe("/opt/login/bin:/usr/bin:/bin");
    const pid = Number(readFileSync(join(tmp, "grandchild.pid"), "utf8"));
    expect(await gone(pid), why(pid, "shell")).toBe(true);
  });

  test("a_shell_that_exits_without_the_markers_answers_nothing_at_once", async () => {
    const sh = join(tmp, "zsh");
    writeFileSync(sh, "#!/bin/sh\necho 'no markers here'\nexit 0\n");
    chmodSync(sh, 0o755);
    const t0 = Date.now();
    expect(await resolveLoginPath({ parent: { SHELL: sh, PATH: "/bin" } })).toBeUndefined();
    expect(Date.now() - t0).toBeLessThan(5_000);
  });

  test("the_probe_gets_no_display_or_password_prompt_helper", async () => {
    // A startup file that opens a window or asks for a password must not reach the person (review O2).
    const parent = { SHELL: fakeShell("dash", [], `/usr/bin/env > "${tmp}/env.txt"`), PATH: "/bin", DISPLAY: ":0", WAYLAND_DISPLAY: "wayland-0", SSH_ASKPASS: "/usr/bin/ask", HOME: "/h" };
    expect(await resolveLoginPath({ parent })).toBe("/opt/login/bin:/bin");
    const env = readFileSync(join(tmp, "env.txt"), "utf8");
    expect(env).not.toMatch(/^(DISPLAY|WAYLAND_DISPLAY|SSH_ASKPASS)=/m);
    expect(env).toMatch(/^HOME=\/h$/m);
    expect(env).toMatch(/^FIN_RESOLVING_LOGIN_PATH=1$/m);
  });

  test("a_csh_family_shell_is_asked_without_login_flags", async () => {
    // tcsh takes `-l` only as its sole argument, so `-l -c` and `-i -l -c` fail there; `-c`
    // reads `.tcshrc` (or `.cshrc`), where csh users set `path`.
    for (const name of ["tcsh", "csh"]) {
      const parent = { SHELL: fakeShell(name, [], `printf '%s\\n' "$@" > "${tmp}/${name}.args"`), PATH: "/bin" };
      expect(await resolveLoginPath({ parent }), name).toBe("/opt/login/bin:/bin");
      expect(readFileSync(join(tmp, `${name}.args`), "utf8").split("\n")[0], name).toBe("-c");
    }
  });
});

/** Lets a read that settled at once finish its bookkeeping. */
const settle = () => new Promise((r) => setTimeout(r, 0));

describe("a failed read", () => {
  test("is_not_kept_but_tried_again_in_the_background_after_a_growing_backoff", async () => {
    let now = 1_000_000;
    const answers: Array<string | undefined> = [undefined, undefined, "/opt/x/bin:/bin"];
    let reads = 0;
    const logged: string[] = [];
    // A shell on disk, as `loginShell` names only one that exists (there is no `/bin/zsh` on Windows).
    const zsh = join(tmp, "zsh");
    writeFileSync(zsh, "#!/bin/sh\n");
    const get = loginPathResolver({ parent: { SHELL: zsh }, now: () => now, log: (m) => logged.push(m), read: async () => answers[reads++] });
    // The first read: the caller waits for it.
    expect(await get()).toBeUndefined();
    expect(reads).toBe(1);
    expect(get.warning()).toMatchObject({ code: "LOGIN_PATH_UNREAD", details: { shell: zsh, attempts: 1, retryInMs: LOGIN_RETRY_MIN_MS } });
    expect(logged).toHaveLength(1);
    expect(logged[0]).toMatch(/LOGIN_PATH_UNREAD/);
    // Within the backoff no shell is started, and the warning counts down.
    now += LOGIN_RETRY_MIN_MS - 1000;
    expect(await get()).toBeUndefined();
    expect(reads).toBe(1);
    expect(get.warning()?.details).toMatchObject({ retryInMs: 1000 });
    // After it, a read starts in the background; the caller gets finisherd's PATH at once.
    now += 1000;
    expect(await get()).toBeUndefined();
    expect(reads).toBe(2);
    await settle();
    expect(get.warning()?.details).toMatchObject({ attempts: 2, retryInMs: 2 * LOGIN_RETRY_MIN_MS });
    now += 2 * LOGIN_RETRY_MIN_MS;
    expect(await get()).toBeUndefined();
    expect(reads).toBe(3);
    await settle();
    // The background read answered: the next caller gets it, and it is kept.
    expect(await get()).toBe("/opt/x/bin:/bin");
    expect(get.warning()).toBeUndefined();
    expect(await get()).toBe("/opt/x/bin:/bin");
    expect(reads).toBe(3);
  });

  test("a_session_start_never_waits_on_a_retry", async () => {
    let now = 0;
    let reads = 0;
    let release!: (v: string) => void;
    const hang = new Promise<string>((r) => (release = r));
    const get = loginPathResolver({ parent: { SHELL: "/bin/sh" }, now: () => now, read: async () => (reads++ === 0 ? undefined : hang) });
    expect(await get()).toBeUndefined();
    now += LOGIN_RETRY_MAX_MS;
    // The retry hangs (an rc file that never returns): callers still answer at once, and only one read runs.
    const t0 = Date.now();
    expect(await get()).toBeUndefined();
    expect(await get()).toBeUndefined();
    // The retry never answers until released, so a caller that waited on it would hang: the
    // bound is a latency budget, absolute only on a quiet machine.
    expect(Date.now() - t0).toBeLessThan(STRICT ? 100 : 5_000);
    expect(reads).toBe(2);
    release("/late/bin");
    await settle();
    expect(await get()).toBe("/late/bin");
  });

  test("concurrent_first_callers_share_one_read_and_the_wait_is_capped", async () => {
    let now = 0;
    let reads = 0;
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const get = loginPathResolver({ parent: { SHELL: "/bin/sh" }, now: () => now, read: async () => (reads++, await gate, undefined) });
    const both = Promise.all([get(), get()]);
    release();
    expect(await both).toEqual([undefined, undefined]);
    expect(reads).toBe(1);
    for (let n = 0; n < 20; n++) {
      now += LOGIN_RETRY_MAX_MS;
      await get();
      await settle();
    }
    expect(reads).toBe(21);
    expect(get.warning()?.details).toMatchObject({ attempts: 21, retryInMs: LOGIN_RETRY_MAX_MS });
  });

  test("the_fix_names_the_commands_and_limits_this_shell_is_asked_with", async () => {
    const fix = async (shell: string) => {
      const get = loginPathResolver({ parent: { SHELL: shell }, read: async () => undefined });
      await get();
      return get.warning()?.fix ?? "";
    };
    // Where the parent's SHELL does not exist, `loginShell` asks the account's: stand-ins on disk.
    const zsh = join(tmp, "zsh");
    const tcsh = join(tmp, "tcsh");
    const dash = join(tmp, "dash");
    for (const f of [zsh, tcsh, dash]) {
      writeFileSync(f, "#!/bin/sh\n");
      chmodSync(f, 0o755);
    }
    expect(await fix(zsh)).toContain(`${zsh} -i -l -c 'printenv PATH'`);
    expect(await fix(zsh)).toMatch(/20 seconds/);
    expect(await fix(zsh)).toContain(`${zsh} -l -c 'printenv PATH'`);
    expect(await fix(zsh)).toMatch(/10 seconds/);
    expect(await fix(tcsh)).toContain(`${tcsh} -c 'printenv PATH'`);
    // The flag as an argument (the temp folder's random name may hold `-l` or `-i` itself).
    expect(await fix(tcsh)).not.toMatch(/ -l /);
    expect(await fix(dash)).toContain(`${dash} -l -c 'printenv PATH'`);
    expect(await fix(dash)).not.toMatch(/ -i /);
  });

  test("the_servers_failed_read_is_one_of_the_agent_runtimes_warnings", async () => {
    const enforced = { kind: "enforced" } as const;
    const status = { os: "linux", agent: enforced, hook: enforced, worker: enforced, plugin: enforced } as unknown as SandboxStatus;
    let fail = true;
    let now = 0;
    const get = loginPathResolver({ parent: { SHELL: "/bin/sh" }, now: () => now, read: async () => (fail ? undefined : "/bin") });
    const remove = pushLoginPathWarningSource(get.warning);
    try {
      expect(loginPathWarning()).toBeUndefined();
      expect(agentWarnings(status)).toEqual([]);
      await get();
      expect(agentWarnings(status)).toEqual([expect.objectContaining({ code: "LOGIN_PATH_UNREAD", details: expect.objectContaining({ shell: "/bin/sh" }) })]);
      fail = false;
      now += LOGIN_RETRY_MAX_MS;
      await get();
      await settle();
      expect(await get()).toBe("/bin");
      expect(agentWarnings(status)).toEqual([]);
    } finally {
      remove();
    }
  });

  test("a_logger_that_throws_neither_fails_the_read_nor_leaves_a_rejection", async () => {
    // Re-review O4: a background retry whose logger throws must not crash the server.
    let now = 0;
    let reads = 0;
    const get = loginPathResolver({ parent: { SHELL: "/bin/sh" }, now: () => now, log: () => { throw new Error("log down"); }, read: async () => (reads++, undefined) });
    expect(await get()).toBeUndefined();
    now += LOGIN_RETRY_MAX_MS;
    expect(await get()).toBeUndefined();
    await settle();
    expect(reads).toBe(2);
    expect(get.warning()?.details).toMatchObject({ attempts: 2 });
  });

  // Windows has no login shell to start (`resolveLoginPath` answers nothing there), so no read is in flight to end.
  test.skipIf(WIN)("close_ends_a_read_in_flight_and_kills_its_shells", async () => {
    // Re-review O5: a stopping server does not wait on a hanging startup file, nor leave it running.
    const parent = { SHELL: fakeShell("zsh", ["interactive", "login"]), PATH: "/bin" };
    const get = loginPathResolver({ parent });
    const pending = get();
    expect(await until(() => existsSync(join(tmp, "interactive.pid")) && existsSync(join(tmp, "login.pid")))).toBe(true);
    const t0 = Date.now();
    get.close();
    expect(await pending).toBeUndefined();
    // Below the 10 s login limit even under load: a close that did not end the read waits it out.
    expect(Date.now() - t0).toBeLessThan(STRICT ? 1_000 : 9_000);
    for (const kind of ["interactive", "login"]) {
      const pid = Number(readFileSync(join(tmp, `${kind}.pid`), "utf8"));
      expect(await gone(pid), why(pid, kind)).toBe(true);
    }
    // Closed: no further read starts.
    expect(await get()).toBeUndefined();
  });

  test("a_read_in_flight_keeps_no_process_alive_and_its_shells_go_with_it", async () => {
    // Re-review O5: the shells' timers and pipes are unref'd, and an exiting process kills them.
    const parent = { SHELL: fakeShell("zsh", ["interactive", "login"]), PATH: "/bin" };
    // A file URL, not a path: an ESM loader on Windows reads `c:\…` as a URL scheme.
    const mod = new URL("../src/sandbox/login-path.ts", import.meta.url).href;
    // The shells' limits are held far past the spawn's guard: a timer or a pipe left ref'd keeps
    // the child alive for at least the stand-ins' 300 s sleep, so an exit within the guard proves
    // neither is, however slowly a loaded machine starts `node`. The absolute budget is strict only.
    const hold = 600_000;
    const script = `import(${JSON.stringify(mod)}).then((m) => { void m.resolveLoginPath({ parent: ${JSON.stringify(parent)}, interactiveMs: ${hold}, loginMs: ${hold} }); });`;
    const t0 = Date.now();
    const r = spawnSync(process.execPath, ["--input-type=module", "-e", script], { encoding: "utf8", timeout: 60_000 });
    expect(r.signal, r.stderr).toBeNull();
    expect(r.status, r.stderr).toBe(0);
    if (STRICT) expect(Date.now() - t0).toBeLessThan(10_000);
    for (const kind of ["interactive", "login"]) {
      const f = join(tmp, `${kind}.pid`);
      if (!existsSync(f)) continue;
      const pid = Number(readFileSync(f, "utf8"));
      // Killed as the child exits, then reaped by whoever inherits it: a wait, not a single look.
      expect(await gone(pid), why(pid, kind)).toBe(true);
    }
  });

  test("a_read_that_throws_counts_as_a_failure", async () => {
    const get = loginPathResolver({ parent: { SHELL: "/bin/sh" }, read: async () => Promise.reject(new Error("boom")) });
    expect(await get()).toBeUndefined();
    expect(get.warning()?.code).toBe("LOGIN_PATH_UNREAD");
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

describe("the secret files the login shell names (#189)", () => {
  test.skipIf(WIN)("sops_age_key_file_is_read_with_the_path", async () => {
    const sh = fakeShell("zsh");
    const env = await resolveLoginEnv({ parent: { SHELL: sh, PATH: "/usr/bin:/bin", SOPS_AGE_KEY_FILE: "/keys/age.txt" } });
    expect(env).toEqual({ path: "/opt/interactive/bin:/usr/bin:/bin", secretFiles: ["/keys/age.txt"], homes: {} });
    const none = await resolveLoginEnv({ parent: { SHELL: sh, PATH: "/usr/bin:/bin" } });
    expect(none?.secretFiles).toEqual([]);
    const once = loginPathResolver({ parent: { SHELL: sh, PATH: "/usr/bin:/bin", SOPS_AGE_KEY_FILE: "/keys/age.txt" } });
    expect(once.secretFiles()).toEqual([]);
    await once();
    expect(once.secretFiles()).toEqual(["/keys/age.txt"]);
  });

  test("only_an_absolute_single_line_file_is_taken", () => {
    const m = "M";
    expect(parseLoginFiles(`${m}/bin${m}/k.txt\n${m}`, m)).toEqual(["/k.txt"]);
    expect(parseLoginFiles(`${m}/bin${m}rel.txt${m}`, m)).toEqual([]);
    expect(parseLoginFiles(`${m}/bin${m}${m}`, m)).toEqual([]);
    expect(parseLoginFiles(`${m}/bin${m}`, m)).toEqual([]);
  });

  // Re-check 3, B1: fin-sandbox refuses a path that is not normalised, which would refuse every
  // session; the value is normalised (or dropped) here.
  test.skipIf(WIN)("every_named_key_file_is_read", async () => {
    const sh = fakeShell("zsh");
    const env = await resolveLoginEnv({
      parent: { SHELL: sh, PATH: "/usr/bin:/bin", SOPS_AGE_KEY_FILE: "/k/a.txt", SOPS_AGE_SSH_PRIVATE_KEY_FILE: "/k/id", MISE_SOPS_AGE_KEY_FILE: "/k/m.txt", XDG_CONFIG_HOME: "/x/cfg" },
    });
    expect(env?.secretFiles).toEqual(["/k/a.txt", "/k/id", "/k/m.txt", "/x/cfg/sops/age/keys.txt"]);
    // `finisherd`'s own environment gives the same list (the fallback when the read fails).
    expect(secretFilesOf({ SOPS_AGE_KEY_FILE: "/k//a.txt/", XDG_CONFIG_HOME: "rel" })).toEqual(["/k/a.txt"]);
  });

  // Re-check 4: the secret variables too are read without the external `printenv` (a login
  // `PATH` without `/usr/bin` read them as empty: fail open); a read whose markers are not all
  // there is a failed read (`LOGIN_PATH_UNREAD`), never an empty list.
  test.skipIf(WIN)("secret_vars_are_read_without_printenv_and_a_short_read_fails_closed", async () => {
    const sh = fakeShell("zsh");
    const env = await resolveLoginEnv({ parent: { SHELL: sh, PATH: "/bin", SOPS_AGE_KEY_FILE: "/k/a.txt" } });
    expect(env?.secretFiles).toEqual(["/k/a.txt"]);
    // An answer that stops after `PATH` (a variable's read failed): no answer at all.
    const m = "M";
    expect(parseLoginEnv(`${m}/bin${m}`, m)).toBeUndefined();
    expect(parseLoginEnv(`${m}/bin${m}/k.txt${m}${m}${m}`, m)).toBeUndefined();
    // The CLI home variables follow (#874): an answer without their markers is a failed read too.
    expect(parseLoginEnv(`${m}/bin${m}/k.txt${m}${m}${m}${m}`, m)).toBeUndefined();
    expect(parseLoginEnv(`${m}/bin${m}/k.txt${m}${m}${m}${m}${m}${m}`, m)).toEqual({ path: "/bin", secretFiles: ["/k.txt"], homes: {} });
  });

  test("the_named_file_is_normalised", () => {
    const m = "M";
    const one = (v: string) => parseLoginFiles(`${m}/bin${m}${v}${m}`, m);
    expect(one("/h/.config//sops/age/keys.txt")).toEqual(["/h/.config/sops/age/keys.txt"]);
    expect(one("/h/keys.txt/")).toEqual(["/h/keys.txt"]);
    expect(one("/h/./sops/keys.txt")).toEqual(["/h/sops/keys.txt"]);
    expect(one("/h/x/../keys.txt")).toEqual(["/h/keys.txt"]);
    expect(one("/")).toEqual([]);
    expect(one("//")).toEqual([]);
    expect(one("/h/k\r.txt")).toEqual([]);
  });
});

describe("the CLI homes the login shell sets (#874, owner decision B)", () => {
  test.skipIf(WIN)("claude_config_dir_and_codex_home_are_read_with_the_path", async () => {
    const sh = fakeShell("zsh", [], 'CLAUDE_CONFIG_DIR=/login/claude; CODEX_HOME=/login/codex; export CLAUDE_CONFIG_DIR CODEX_HOME');
    const env = await resolveLoginEnv({ parent: { SHELL: sh, PATH: "/usr/bin:/bin" } });
    expect(env?.homes).toEqual({ CLAUDE_CONFIG_DIR: "/login/claude", CODEX_HOME: "/login/codex" });
    expect(env?.path).toBe("/opt/interactive/bin:/usr/bin:/bin");
    // A plain sh login shell too; unset ones are absent.
    const plain = await resolveLoginEnv({ parent: { SHELL: fakeShell("sh", [], "CODEX_HOME=/c; export CODEX_HOME"), PATH: "/usr/bin:/bin" } });
    expect(plain?.homes).toEqual({ CODEX_HOME: "/c" });
    // The resolver hands them on once its read answered.
    const r = loginPathResolver({ parent: { SHELL: sh, PATH: "/usr/bin:/bin" } });
    expect(await r.homes()).toEqual({ CLAUDE_CONFIG_DIR: "/login/claude", CODEX_HOME: "/login/codex" });
  });

  test("a_home_is_kept_as_printed_one_line_and_never_empty", () => {
    const m = "M";
    const homes = (claude: string, codex: string) => parseLoginEnv(`${m}/bin${m}${m}${m}${m}${m}${claude}${m}${codex}${m}`, m)?.homes;
    expect(homes("/a\n", "/b")).toEqual({ CLAUDE_CONFIG_DIR: "/a", CODEX_HOME: "/b" });
    // A relative one is kept: `cli-home-core.ts` refuses it, naming the login shell.
    expect(homes("rel", "")).toEqual({ CLAUDE_CONFIG_DIR: "rel" });
    // A line break is kept as printed, for `chooseCliHome` to refuse (`homeHasNewline`); blank is unset.
    expect(homes("/a\n/b", "  ")).toEqual({ CLAUDE_CONFIG_DIR: "/a\n/b" });
    expect(homes("/a\r", "")).toEqual({ CLAUDE_CONFIG_DIR: "/a\r" });
  });

  test("refresh_reads_the_login_shell_again (a person's fresh: true)", async () => {
    let path = "/one";
    let reads = 0;
    const r = loginPathResolver({ read: async () => (reads++, path) });
    expect(await r()).toBe("/one");
    path = "/two";
    expect(await r()).toBe("/one");
    r.refresh();
    expect(await r()).toBe("/two");
    expect(reads).toBe(2);
  });

  test("a_stale_read_never_publishes_after_refresh (review of e1c555581)", async () => {
    // The first read is slow; a refresh starts a second, which answers first.
    const gates: Array<(v: { path: string; secretFiles: string[]; homes: Record<string, string> }) => void> = [];
    const r = loginPathResolver({ readEnv: () => new Promise((resolve) => gates.push(resolve)) });
    const old = r();
    r.refresh();
    const fresh = r();
    expect(gates).toHaveLength(2);
    gates[1]!({ path: "/new", secretFiles: [], homes: { CODEX_HOME: "/h/new" } });
    expect(await fresh).toBe("/new");
    // The slow one lands after it: its own caller gets it, the resolver keeps the newer answer.
    gates[0]!({ path: "/old", secretFiles: ["/old/key"], homes: { CODEX_HOME: "/h/old" } });
    expect(await old).toBe("/old");
    expect(await r()).toBe("/new");
    expect(await r.homes()).toEqual({ CODEX_HOME: "/h/new" });
    expect(r.secretFiles()).toEqual([]);
  });
});
