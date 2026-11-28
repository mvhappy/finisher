// A session's own commands cannot read the server's keys (#189; the shared case of every OS):
// `rotateKeys`' `local.key` and `console.key` under `<server-data>/auth/`, read by a process of a
// real session sandbox, with the host's real sandbox status.
// - Linux and macOS: where the `agent` row is in `READY` the session's processes start under the
//   launcher, whose profile is deny-default (Landlock, Seatbelt: server data is never granted, and
//   listed as a denied path too); elsewhere the case is skipped
//   (a failure under `FIN_REQUIRE_SANDBOX=1` or `FIN_REQUIRE_LANDLOCK=1`).
// - Windows: the session runs `direct` (O10), each process through `fin-sandbox-exec --restricted`,
//   a restricted copy of the server's token with the logon SID deny-only, and the keys are granted
//   through the server's logon SID alone (owner decision 2026-11-28, option B): the user's own
//   processes in the same logon session (this test, as `fin` would) still read them, and a session
//   command cannot take their DACL over either.
// And the session's normal work is unchanged: its workspace, a shell, a Node child, exit codes.
// The Rust half is `fin-sandbox`'s `escape_common` (`server_data.json`, "read auth/local.key") and,
// on Windows, `restricted_windows.rs`.
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, expect, test } from "vitest";
import { openSessionSandbox } from "../src/agent/sandbox.ts";
import { authDir, KEY_FILES, rotateKeys } from "../src/auth/keys.ts";

const WIN = process.platform === "win32";
// TODO(#189): skipped on Windows until l4-189-windows-ready lands (its restricted tree and key
// DACLs); without them a Windows session runs `direct` and reads the keys. l4 removes this.
const WINDOWS_PENDING = WIN;
const require = process.env.FIN_REQUIRE_SANDBOX === "1" || process.env.FIN_REQUIRE_LANDLOCK === "1";
const SESSION = { id: "01S0000000000000000000000K", projectId: "01P0000000000000000000000K", harness: "fake", mode: "draft" } as unknown as Session;
/** A denied read: Windows' `type`, Landlock's `cat`, Seatbelt's `cat`. */
const DENIED = /Access is denied|Permission denied|Operation not permitted/i;

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-keys-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

/** Whether a session's processes are confined here (Windows: always, by the restricted tree); else skip. */
function confined(name: string): boolean {
  if (WIN) return true;
  const m = sandboxStatus().agent;
  if (m.kind === "enforced") return true;
  expect(require, `${name}: FIN_REQUIRE_SANDBOX=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
  return false;
}

/** `argv` as a process of a session over `serverData`; its exit code and output. */
async function inSession(serverData: string, argv: readonly string[]): Promise<{ code: number | null; out: string; err: string }> {
  const dir = join(tmp, "P");
  mkdirSync(dir, { recursive: true });
  return Effect.runPromise(
    Effect.scoped(
      Effect.flatMap(openSessionSandbox(SESSION, "fake", { serverData, projectDirOf: () => dir, finPath: process.execPath, localEndpoint: join(serverData, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:9", killGraceMs: 2000 }), (box) =>
        Effect.promise(async () => {
          expect(box.mode).toBe(WIN ? "direct" : "launcher");
          const c = await Effect.runPromise(box.spawn([...argv], { cwd: box.workspace, stdio: "pipe" }));
          const text = (s: NodeJS.ReadableStream | null) =>
            new Promise<string>((resolve) => {
              let t = "";
              s?.on("data", (b: Buffer) => (t += b.toString()));
              s?.on("end", () => resolve(t));
            });
          const [out, err] = await Promise.all([text(c.stdout), text(c.stderr)]);
          const { code } = await c.exited;
          return { code, out, err };
        }),
      ),
    ),
  );
}

const read = (path: string) => (WIN ? ["cmd.exe", "/d", "/c", "type", path] : ["/bin/cat", path]);

test.skipIf(WINDOWS_PENDING)("a_session_command_cannot_read_the_servers_keys", async () => {
  if (!confined("a_session_command_cannot_read_the_servers_keys")) return;
  const serverData = join(tmp, "data");
  rotateKeys(serverData);
  for (const name of [KEY_FILES.local, KEY_FILES.console]) {
    const key = join(authDir(serverData), name);
    // The control: the server and the user's own processes read it.
    expect(readFileSync(key, "utf8")).toMatch(/^[A-Za-z0-9_-]{43}\n$/);
    const [cmd, ...args] = read(key);
    expect(execFileSync(cmd!, args, { encoding: "utf8" })).toMatch(/^[A-Za-z0-9_-]{43}/);
    const r = await inSession(serverData, read(key));
    expect(r.code, `ESCAPE? a session's command read ${name}: ${r.out}`).not.toBe(0);
    expect(r.out).toBe("");
    expect(r.err).toMatch(DENIED);
    // Windows: nor by taking the DACL over (the session runs as the file's owner).
    if (WIN) {
      const take = await inSession(serverData, ["icacls.exe", key, "/grant", "*S-1-1-0:F"]);
      expect(take.code, `ESCAPE? a session's command rewrote ${name}'s DACL: ${take.out}`).not.toBe(0);
      expect((await inSession(serverData, read(key))).out).toBe("");
    }
  }
});

test.skipIf(WINDOWS_PENDING)("a_session_command_still_does_its_normal_work", async () => {
  if (!confined("a_session_command_still_does_its_normal_work")) return;
  const serverData = join(tmp, "data");
  rotateKeys(serverData);
  const shell = WIN ? ["cmd.exe", "/d", "/c", "echo hi> made.txt& type made.txt& exit 3"] : ["/bin/sh", "-c", "echo hi > made.txt; cat made.txt; exit 3"];
  const r = await inSession(serverData, shell);
  expect([r.code, r.out.trim()]).toEqual([3, "hi"]);
  // Node itself starts there and spawns a child of its own.
  const n = await inSession(serverData, [process.execPath, "-e", "const r = require('child_process').spawnSync(process.execPath, ['-e', 'process.stdout.write(\"child\")']); process.stdout.write(String(r.stdout)); process.exit(r.status)"]);
  expect([n.code, n.out]).toEqual([0, "child"]);
});

test.runIf(WIN && !WINDOWS_PENDING)("windows_the_user_reads_the_keys_from_an_unrestricted_process_of_the_logon_session", () => {
  const serverData = join(tmp, "data");
  const keys = rotateKeys(serverData);
  const r = spawnSync(process.execPath, ["-e", `process.stdout.write(require('fs').readFileSync(${JSON.stringify(join(authDir(serverData), KEY_FILES.local))}, 'utf8'))`], { encoding: "utf8" });
  expect(r.status).toBe(0);
  expect(r.stdout.trim()).toBe(Buffer.from(keys.local).toString("base64url"));
});
