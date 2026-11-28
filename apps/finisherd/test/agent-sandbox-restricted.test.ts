// The agent CLI tree on Windows (owner decision 2026-11-28, #189 option B; spec 7 §25.4): a
// session that runs `direct` there (O10: every CLI session; any session while the `agent` profile
// is not ready) starts each process through `fin-sandbox-exec --restricted`, a restricted copy of
// the server's token with the logon SID deny-only, and the server's per-start keys are granted
// through its logon SID alone (`rotateKeys`). So a session's own command cannot read
// `auth/local.key` or `console.key`, while the user's own processes in the same logon session
// (this test, as `fin` would) still can, and the session's normal work (its workspace, a shell,
// its exit codes) is unchanged. Windows only; the Rust half is `fin-sandbox`'s
// `restricted_windows.rs`.
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { openSessionSandbox } from "../src/agent/sandbox.ts";
import { authDir, KEY_FILES, rotateKeys } from "../src/auth/keys.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";

const WIN = process.platform === "win32";
const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const SESSION = { id: "01S0000000000000000000000R", projectId: "01P0000000000000000000000R", harness: "fake", mode: "draft" } as unknown as Session;

let tmp: string;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "agent-restricted-"));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

/** Runs `argv` as a process of a `direct` session over `serverData`; its exit code and output. */
async function inSession(serverData: string, argv: readonly string[]): Promise<{ code: number | null; out: string; err: string }> {
  const dir = join(tmp, "P");
  mkdirSync(dir, { recursive: true });
  return Effect.runPromise(
    Effect.scoped(
      Effect.flatMap(openSessionSandbox(SESSION, "fake", { serverData, projectDirOf: () => dir, finPath: process.execPath, localEndpoint: "x", status: NOT_READY, killGraceMs: 2000 }), (box) =>
        Effect.promise(async () => {
          expect(box.mode).toBe("direct");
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

describe.runIf(WIN)("the restricted CLI tree (Windows, option B)", () => {
  test("a_session_command_cannot_read_the_servers_keys", async () => {
    const serverData = join(tmp, "data");
    rotateKeys(serverData);
    for (const name of [KEY_FILES.local, KEY_FILES.console]) {
      const key = join(authDir(serverData), name);
      // The server and the user's own processes in its logon session read it.
      expect(readFileSync(key, "utf8")).toMatch(/^[A-Za-z0-9_-]{43}\n$/);
      expect(execFileSync("cmd.exe", ["/d", "/c", "type", key], { encoding: "utf8" })).toMatch(/^[A-Za-z0-9_-]{43}/);
      const r = await inSession(serverData, ["cmd.exe", "/d", "/c", "type", key]);
      expect(r.code, `ESCAPE? a session's command read ${name}: ${r.out}`).not.toBe(0);
      expect(r.out).toBe("");
      expect(r.err).toMatch(/Access is denied/i);
      // Nor by taking the DACL over (the session runs as the file's owner).
      const take = await inSession(serverData, ["icacls.exe", key, "/grant", "*S-1-1-0:F"]);
      expect(take.code, `ESCAPE? a session's command rewrote ${name}'s DACL: ${take.out}`).not.toBe(0);
    }
  });

  test("a_session_command_still_does_its_normal_work", async () => {
    const serverData = join(tmp, "data");
    rotateKeys(serverData);
    const r = await inSession(serverData, ["cmd.exe", "/d", "/c", "echo hi> made.txt& type made.txt& exit 3"]);
    expect([r.code, r.out.trim()]).toEqual([3, "hi"]);
    // Node itself starts there and spawns a child of its own.
    const n = await inSession(serverData, [process.execPath, "-e", "const r = require('child_process').spawnSync(process.execPath, ['-e', 'process.stdout.write(\"child\")']); process.stdout.write(String(r.stdout)); process.exit(r.status)"]);
    expect([n.code, n.out]).toEqual([0, "child"]);
  });

  test("the_user_reads_the_keys_from_an_unrestricted_process_of_the_logon_session", () => {
    const serverData = join(tmp, "data");
    const keys = rotateKeys(serverData);
    const r = spawnSync(process.execPath, ["-e", `process.stdout.write(require('fs').readFileSync(${JSON.stringify(join(authDir(serverData), KEY_FILES.local))}, 'utf8'))`], { encoding: "utf8" });
    expect(r.status).toBe(0);
    expect(r.stdout.trim()).toBe(Buffer.from(keys.local).toString("base64url"));
  });
});
