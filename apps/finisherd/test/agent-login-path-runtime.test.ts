// The login `PATH`'s warning belongs to the runtime that reads it (review of #551): each agent
// runtime makes its own resolver the source of `LOGIN_PATH_UNREAD` (`agent/warnings.ts`), one
// given without a warning (a test's plain function) hides it, and stopping a runtime removes its
// own source, so the runtime before it shows again and one server's failed read never shows in
// another's warnings.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { loginPathResolver, loginPathWarning } from "../src/sandbox/login-path.ts";
import { AgentServer } from "./support/agent-server.ts";

const hooks = process.env.FIN_TEST_HOOKS;
let tmp: string;
const servers: AgentServer[] = [];

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  tmp = mkdtempSync(join(tmpdir(), "finisherd-login-path-"));
});
afterEach(async () => {
  for (const s of servers.splice(0)) await s.stop();
});
afterAll(() => {
  rmSync(tmp, { recursive: true, force: true });
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

function server(name: string, loginPath: () => Promise<string | undefined>): AgentServer {
  const data = join(tmp, name);
  mkdirSync(data, { recursive: true, mode: 0o700 });
  const s = new AgentServer(data, { timers: false, loginPath });
  servers.push(s);
  return s;
}

test("each_runtime_sets_the_warning_source_and_clears_it_when_it_stops", async () => {
  const failing = loginPathResolver({ parent: { SHELL: "/bin/sh" }, read: async () => undefined });
  await failing();
  expect(failing.warning()?.code).toBe("LOGIN_PATH_UNREAD");
  const a = server("a", failing);
  await a.start();
  expect(loginPathWarning()?.code).toBe("LOGIN_PATH_UNREAD");
  await a.stop();
  servers.splice(servers.indexOf(a), 1);
  expect(loginPathWarning()).toBeUndefined();
});

test("a_runtime_built_later_replaces_an_earlier_ones_source", async () => {
  const failing = loginPathResolver({ parent: { SHELL: "/bin/sh" }, read: async () => undefined });
  await failing();
  await server("a", failing).start();
  expect(loginPathWarning()?.code).toBe("LOGIN_PATH_UNREAD");
  // A plain function has no warning of its own: the source is cleared, not left on A's.
  await server("b", async () => "/bin").start();
  expect(loginPathWarning()).toBeUndefined();
});

test("a_runtime_that_stops_first_hands_the_warning_back_to_the_one_before_it", async () => {
  // Runtime A (failing read) then B (no warning); B stops first: A's warning shows again (re-review O3).
  const failing = loginPathResolver({ parent: { SHELL: "/bin/sh" }, read: async () => undefined });
  await failing();
  await server("a", failing).start();
  const b = server("b", async () => "/bin");
  await b.start();
  expect(loginPathWarning()).toBeUndefined();
  await b.stop();
  servers.splice(servers.indexOf(b), 1);
  expect(loginPathWarning()?.code).toBe("LOGIN_PATH_UNREAD");
});
