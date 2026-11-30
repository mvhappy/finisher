// The user's own toolchains in a confined CLI session (owner answer O11, spec 7 §8.6.5; #551):
// under the real launcher on Linux and macOS a session's processes get the login `PATH` and read the
// install roots it names and the home list (`fin_sandbox::profile::user_toolchains`), so a
// toolchain installed under the home runs, while the rest of the home, its secrets and every
// write outside the session's roots stay denied. `FIN_REQUIRE_LANDLOCK=1` (Linux) or
// `FIN_REQUIRE_SANDBOX=1` turns the skip on a host without the mechanism into a failure.
import { chmodSync, existsSync, linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { openSessionSandbox, type SessionSandbox } from "../src/agent/sandbox.ts";
import { assertSpawnEnv, optionalSessionKeys, sessionKeys } from "../src/agent/sandbox-env.ts";
import { withUserToolchains } from "../src/agent/sandbox-toolchain.ts";
import { resolveFinPath } from "../src/agent/settings.ts";

const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);
const require = process.env.FIN_REQUIRE_LANDLOCK === "1" || process.env.FIN_REQUIRE_SANDBOX === "1";
// O11's lists exist for Linux and macOS (Seatbelt answers EPERM, Landlock EACCES).
const CONFINED_OS = process.platform === "linux" || process.platform === "darwin";
const DENIED = /Permission denied|Operation not permitted/;
// This host's own Node, installed under the user's home by mise or nvm: the second case runs only
// then, and says so when it does not (review O5).
const NODE_UNDER_HOME = realpathSync(process.execPath).startsWith(`${realpathSync(homedir())}/`);
const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
const SESSION = { id: "01S0000000000000000000000A", projectId: "01P0000000000000000000000A", harness: "fake", mode: "draft" } as unknown as Session;

let tmp: string;
beforeAll(() => {
  // The rows this suite needs, whatever `READY` holds (the test-hooks build adds them).
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-toolchain-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

function enforced(name: string): boolean {
  const m = sandboxStatus().agent;
  if (m.kind === "enforced" && existsSync(FIN)) return true;
  expect(require, `${name}: FIN_REQUIRE_LANDLOCK/SANDBOX=1 but the agent profile is ${JSON.stringify(m)} (fin built: ${existsSync(FIN)})`).toBe(false);
  return false;
}

/** A session sandbox on `home` whose user's login `PATH` is `login` (finisherd's own: `/usr/bin:/bin`). */
async function open(home: string, login: string, secrets: readonly string[] = []): Promise<{ box: SessionSandbox; scope: Scope.Closeable }> {
  const data = join(tmp, "data");
  const dir = join(tmp, "P");
  for (const d of [data, dir]) mkdirSync(d, { recursive: true });
  const scope = await Effect.runPromise(Scope.make());
  const parent = { ...process.env, HOME: home, PATH: "/usr/bin:/bin" };
  const box = await Effect.runPromise(
    Scope.provide(scope)(
      openSessionSandbox(SESSION, "fake", { serverData: data, projectDirOf: () => dir, finPath: FIN, localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:9", parent, loginPath: async () => login, loginSecrets: () => secrets, killGraceMs: 2000 }),
    ),
  );
  return { box, scope };
}

/** `sh -c script` in the session, its exit code and output. */
async function sh(box: SessionSandbox, script: string): Promise<{ code: number | null; out: string; err: string }> {
  const c = await Effect.runPromise(box.spawn(["/bin/sh", "-c", script], { cwd: box.workspace, stdio: "pipe" }));
  c.stdin.end();
  let out = "";
  let err = "";
  c.stdout.on("data", (b) => (out += String(b)));
  c.stderr.on("data", (b) => (err += String(b)));
  const exit = await c.exited;
  return { code: exit.code, out, err };
}

/** An executable `#!/bin/sh` script at `path`. */
function script(path: string, body: string): void {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
}

describe.skipIf(!CONFINED_OS)("a confined session runs the user's own toolchains (O11)", () => {
  test("tools_under_the_home_run_and_the_rest_of_the_home_stays_denied", async () => {
    if (!enforced("tools_under_the_home_run_and_the_rest_of_the_home_stays_denied")) return;
    const home = join(tmp, "home");
    // A tool installed by mise under the home that reads its own install root (`lib/`), one in
    // `~/.local/bin`, one in `~/go/bin` (on the login `PATH`: itself alone, never `~/go` with its
    // sources, review B2), the npm cache; beside them a secret and a folder no grant names.
    const hello = join(home, ".local", "share", "mise", "installs", "hello", "1.0");
    script(join(hello, "bin", "hello"), `cat "$(dirname "$0")/../lib/greeting.txt"`);
    mkdirSync(join(hello, "lib"), { recursive: true });
    writeFileSync(join(hello, "lib", "greeting.txt"), "hello from the home\n");
    script(join(home, ".local", "bin", "mine"), "echo mine");
    script(join(home, "go", "bin", "gotool"), "echo gotool");
    mkdirSync(join(home, "go", "src"), { recursive: true });
    writeFileSync(join(home, "go", "src", "main.go"), "package main\n");
    mkdirSync(join(home, ".npm"), { recursive: true });
    writeFileSync(join(home, ".npm", "cached.txt"), "npm cache\n");
    mkdirSync(join(home, ".ssh"), { recursive: true });
    writeFileSync(join(home, ".ssh", "id_ed25519"), "secret\n");
    mkdirSync(join(home, "notes"), { recursive: true });
    writeFileSync(join(home, "notes", "private.txt"), "private\n");
    const { box, scope } = await open(home, [join(hello, "bin"), join(home, ".local", "bin"), join(home, "go", "bin"), "/usr/bin", "/bin"].join(":"));
    try {
      expect(box.mode).toBe("launcher");
      // The login `PATH` is the session's; its tools run, by name, reading their install root.
      expect(await sh(box, "hello")).toMatchObject({ code: 0, out: "hello from the home\n" });
      expect(await sh(box, "mine")).toMatchObject({ code: 0, out: "mine\n" });
      expect(await sh(box, "gotool")).toMatchObject({ code: 0, out: "gotool\n" });
      expect(await sh(box, `cat ${join(home, ".npm", "cached.txt")}`)).toMatchObject({ code: 0, out: "npm cache\n" });
      // Read-only: no write into a granted root.
      const write = await sh(box, `echo x > ${join(home, ".local", "bin", "planted")}`);
      expect(write.code).not.toBe(0);
      expect(write.err).toMatch(DENIED);
      expect(existsSync(join(home, ".local", "bin", "planted"))).toBe(false);
      // Not the whole home: a secret and an ungranted folder stay denied.
      for (const f of [join(home, ".ssh", "id_ed25519"), join(home, "notes", "private.txt"), join(home, "go", "src", "main.go")]) {
        const r = await sh(box, `cat ${f}`);
        expect(r.code, f).not.toBe(0);
        expect(r.err, f).toMatch(DENIED);
        expect(r.out, f).toBe("");
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });

  // Where this host's Node is not under the home, the synthetic home above stands for it.
  test.skipIf(!NODE_UNDER_HOME)("the_users_own_node_under_the_home_runs_by_name", async () => {
    if (!enforced("the_users_own_node_under_the_home_runs_by_name")) return;
    const home = realpathSync(homedir());
    const node = realpathSync(process.execPath);
    const { box, scope } = await open(home, `${dirname(process.execPath)}:/usr/bin:/bin`);
    try {
      const r = await sh(box, `node -e 'process.stdout.write(process.version)'`);
      expect(r, r.err).toMatchObject({ code: 0, out: process.version });
      // A write outside the session's roots still fails; the user's sign-ins stay unreadable.
      const write = await sh(box, `node -e 'require("fs").writeFileSync(${JSON.stringify(join(dirname(node), "planted"))}, "x")'`);
      expect(write.code).not.toBe(0);
      expect(existsSync(join(dirname(node), "planted"))).toBe(false);
      if (existsSync(join(home, ".ssh"))) {
        const ls = await sh(box, `ls ${join(home, ".ssh")} > /dev/null`);
        expect(ls.code).not.toBe(0);
        expect(ls.err).toMatch(DENIED);
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

describe.skipIf(process.platform === "win32")("the session's PATH names what the grants hold (review S4)", () => {
  test("a_link_outside_every_granted_root_is_written_as_where_it_leads", async () => {
    // `~/bin` links to a folder the grants hold; under the launcher's namespace the link itself,
    // in the home, is not there, so the PATH names the folder. A link inside a granted root
    // (mise's `lts`) stays as the user wrote it; so does one whose target no grant holds.
    const tools = join(tmp, "tools", "bin");
    const mise = join(tmp, "mise");
    for (const d of [tools, join(mise, "26", "bin"), join(tmp, "elsewhere", "bin"), join(tmp, "home")]) mkdirSync(d, { recursive: true });
    symlinkSync(tools, join(tmp, "home", "bin"));
    symlinkSync(join(mise, "26"), join(mise, "lts"));
    symlinkSync(join(tmp, "elsewhere", "bin"), join(tmp, "home", "other"));
    const login = [join(tmp, "home", "bin"), join(mise, "lts", "bin"), join(tmp, "home", "other"), "/usr/bin"].join(":");
    const input = { toolchains: ["/usr/bin"] } as unknown as Parameters<typeof withUserToolchains>[1];
    const got = await withUserToolchains({ PATH: "/usr/bin:/opt/own/bin" }, input, { loginPath: async () => login, userToolchains: () => [tools, mise] }, process.platform);
    expect(got.env.PATH).toBe([tools, join(mise, "lts", "bin"), join(tmp, "home", "other"), "/usr/bin", "/opt/own/bin"].join(":"));
    expect(got.input.toolchains).toEqual(["/usr/bin", tools, mise]);
  });

  test("volta_and_asdf_shims_find_their_granted_root_through_their_variables", async () => {
    // The session's processes have a `HOME` of their own (`tmp/home`), so volta's and asdf's shims
    // would look there: the session names the user's root when the grants hold it (re-review S2).
    const home = join(tmp, "home");
    for (const d of [".volta", ".asdf", ".elan", ".rustup"]) mkdirSync(join(home, d), { recursive: true });
    const input = { home, toolchains: [] } as unknown as Parameters<typeof withUserToolchains>[1];
    const granted = await withUserToolchains({ PATH: "/usr/bin" }, input, { loginPath: async () => undefined, userToolchains: () => [".volta", ".asdf", ".elan", ".rustup"].map((d) => join(home, d)) }, process.platform);
    expect(granted.env.VOLTA_HOME).toBe(join(home, ".volta"));
    expect(granted.env.ASDF_DATA_DIR).toBe(join(home, ".asdf"));
    // elan's and rustup's proxies (`lean`, `cargo`) find their homes the same way (re-review round 3).
    expect(granted.env.ELAN_HOME).toBe(join(home, ".elan"));
    expect(granted.env.RUSTUP_HOME).toBe(join(home, ".rustup"));
    // Not granted (no PATH entry lies in it): not named.
    const not = await withUserToolchains({ PATH: "/usr/bin" }, input, { loginPath: async () => undefined, userToolchains: () => [] }, process.platform);
    expect(not.env.VOLTA_HOME).toBeUndefined();
    expect(not.env.ASDF_DATA_DIR).toBeUndefined();
    expect(not.env.RUSTUP_HOME).toBeUndefined();
    // The session's environment check admits them without needing them, and an adapter cannot set them.
    for (const k of ["VOLTA_HOME", "ASDF_DATA_DIR", "ELAN_HOME", "RUSTUP_HOME"]) {
      expect(optionalSessionKeys("linux").has(k), k).toBe(true);
      expect(sessionKeys("codex", "linux").has(k), k).toBe(false);
      expect(() => assertSpawnEnv({ [k]: "/x" }, { id: "s", harness: "codex" }, "linux"), k).toThrow(/a session variable/);
    }
  });

  test("a_link_to_a_folder_already_on_the_path_is_named_once", async () => {
    const tools = join(tmp, "tools", "bin");
    mkdirSync(tools, { recursive: true });
    symlinkSync(tools, join(tmp, "bin"));
    const input = { toolchains: [] } as unknown as Parameters<typeof withUserToolchains>[1];
    const got = await withUserToolchains({ PATH: "/usr/bin" }, input, { loginPath: async () => `${tools}:${join(tmp, "bin")}`, userToolchains: () => [tools] }, process.platform);
    expect(got.env.PATH).toBe(`${tools}:/usr/bin`);
  });
});

// The secret file the login shell names (`SOPS_AGE_KEY_FILE`, #189) is denied, carved out of the
// toolchain tree that holds it (Seatbelt's deeper deny, Landlock's `enumerate`): the rest of
// that tree stays readable.
describe.skipIf(!CONFINED_OS)("a named secret file is denied (#189)", () => {
  test("the_login_shells_sops_key_file_is_unreadable_in_the_session", async () => {
    if (!enforced("the_login_shells_sops_key_file_is_unreadable_in_the_session")) return;
    const home = join(tmp, "home");
    const key = join(home, ".nvm", "age-key.txt");
    mkdirSync(dirname(key), { recursive: true });
    writeFileSync(key, "AGE-SECRET-KEY-1\n");
    const control = join(home, ".local", "share", "mise", "readable.txt");
    mkdirSync(dirname(control), { recursive: true });
    writeFileSync(control, "ok\n");
    writeFileSync(join(home, ".nvm", "nvm.sh"), "nvm\n");
    const { box, scope } = await open(home, "/usr/bin:/bin", [key]);
    try {
      expect(await sh(box, `cat ${control}`)).toMatchObject({ code: 0, out: "ok\n" });
      // `~/.nvm` holds the key: the tree stays readable, the key does not.
      expect(await sh(box, `cat ${join(home, ".nvm", "nvm.sh")}`)).toMatchObject({ code: 0, out: "nvm\n" });
      const r = await sh(box, `cat ${key}`);
      expect(r.code).not.toBe(0);
      expect(r.out).toBe("");
      expect(r.err).toMatch(DENIED);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});

// Re-check 4: Landlock grants inodes and Seatbelt the other path, so a secret file with a second
// hard link could be read through a granted name: such a secret refuses the sandbox, naming the
// file and the fix (fail closed).
describe.skipIf(process.platform === "win32")("a hard-linked secret file refuses the sandbox (#189)", () => {
  test("a_secret_file_with_two_links_is_sandbox_unavailable", async () => {
    const key = join(tmp, "age.txt");
    writeFileSync(key, "AGE-SECRET-KEY-1\n");
    const input = { home: tmp, toolchains: [] } as unknown as Parameters<typeof withUserToolchains>[1];
    const ok = await withUserToolchains({ PATH: "/usr/bin" }, input, { loginPath: async () => undefined, loginSecrets: () => [key], userToolchains: () => [] }, process.platform);
    expect(ok.input.secretFiles).toContain(key);
    linkSync(key, join(tmp, "copy.txt"));
    await expect(withUserToolchains({ PATH: "/usr/bin" }, input, { loginPath: async () => undefined, loginSecrets: () => [key], userToolchains: () => [] }, process.platform)).rejects.toMatchObject({
      code: "SANDBOX_UNAVAILABLE",
    });
  });
});
