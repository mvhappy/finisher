// The user's own toolchains in a confined CLI session (owner answer O11, spec 7 §8.6.5; #551):
// under the real launcher on Linux a session's processes get the login `PATH` and read the
// install roots it names and the home list (`fin_sandbox::profile::user_toolchains`), so a
// toolchain installed under the home runs, while the rest of the home, its secrets and every
// write outside the session's roots stay denied. `FIN_REQUIRE_LANDLOCK=1` turns the skip on a
// host without Landlock into a failure.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { openSessionSandbox, type SessionSandbox } from "../src/agent/sandbox.ts";
import { resolveFinPath } from "../src/agent/settings.ts";

const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);
const require = process.env.FIN_REQUIRE_LANDLOCK === "1";
const LINUX = process.platform === "linux";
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
  expect(require, `${name}: FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)} (fin built: ${existsSync(FIN)})`).toBe(false);
  return false;
}

/** A session sandbox on `home` whose user's login `PATH` is `login` (finisherd's own: `/usr/bin:/bin`). */
async function open(home: string, login: string): Promise<{ box: SessionSandbox; scope: Scope.Closeable }> {
  const data = join(tmp, "data");
  const dir = join(tmp, "P");
  for (const d of [data, dir]) mkdirSync(d, { recursive: true });
  const scope = await Effect.runPromise(Scope.make());
  const parent = { ...process.env, HOME: home, PATH: "/usr/bin:/bin" };
  const box = await Effect.runPromise(
    Scope.provide(scope)(
      openSessionSandbox(SESSION, "fake", { serverData: data, projectDirOf: () => dir, finPath: FIN, localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:9", parent, loginPath: async () => login, killGraceMs: 2000 }),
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

describe.skipIf(!LINUX)("a confined session runs the user's own toolchains (O11)", () => {
  test("tools_under_the_home_run_and_the_rest_of_the_home_stays_denied", async () => {
    if (!enforced("tools_under_the_home_run_and_the_rest_of_the_home_stays_denied")) return;
    const home = join(tmp, "home");
    // A tool installed under the home that reads its own install root (`lib/`), one in
    // `~/.local/bin`, the npm cache; beside them a secret and a folder no grant names.
    script(join(home, "tools", "hello", "1.0", "bin", "hello"), `cat "$(dirname "$0")/../lib/greeting.txt"`);
    mkdirSync(join(home, "tools", "hello", "1.0", "lib"), { recursive: true });
    writeFileSync(join(home, "tools", "hello", "1.0", "lib", "greeting.txt"), "hello from the home\n");
    script(join(home, ".local", "bin", "mine"), "echo mine");
    mkdirSync(join(home, ".npm"), { recursive: true });
    writeFileSync(join(home, ".npm", "cached.txt"), "npm cache\n");
    mkdirSync(join(home, ".ssh"), { recursive: true });
    writeFileSync(join(home, ".ssh", "id_ed25519"), "secret\n");
    mkdirSync(join(home, "notes"), { recursive: true });
    writeFileSync(join(home, "notes", "private.txt"), "private\n");
    const { box, scope } = await open(home, `${join(home, "tools", "hello", "1.0", "bin")}:${join(home, ".local", "bin")}:/usr/bin:/bin`);
    try {
      expect(box.mode).toBe("launcher");
      // The login `PATH` is the session's; its tools run, by name, reading their install root.
      expect(await sh(box, "hello")).toMatchObject({ code: 0, out: "hello from the home\n" });
      expect(await sh(box, "mine")).toMatchObject({ code: 0, out: "mine\n" });
      expect(await sh(box, `cat ${join(home, ".npm", "cached.txt")}`)).toMatchObject({ code: 0, out: "npm cache\n" });
      // Read-only: no write into a granted root.
      const write = await sh(box, `echo x > ${join(home, ".local", "bin", "planted")}`);
      expect(write.code).not.toBe(0);
      expect(write.err).toMatch(/Permission denied/);
      expect(existsSync(join(home, ".local", "bin", "planted"))).toBe(false);
      // Not the whole home: a secret and an ungranted folder stay denied.
      for (const f of [join(home, ".ssh", "id_ed25519"), join(home, "notes", "private.txt")]) {
        const r = await sh(box, `cat ${f}`);
        expect(r.code, f).not.toBe(0);
        expect(r.err, f).toMatch(/Permission denied/);
        expect(r.out, f).toBe("");
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });

  test("the_users_own_node_under_the_home_runs_by_name", async () => {
    if (!enforced("the_users_own_node_under_the_home_runs_by_name")) return;
    // This host's own Node, installed under the user's home by mise or nvm (where it is not, the
    // synthetic home above stands for it).
    const home = realpathSync(homedir());
    const node = realpathSync(process.execPath);
    if (!node.startsWith(`${home}/`)) return;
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
        expect(ls.err).toMatch(/Permission denied/);
      }
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});
