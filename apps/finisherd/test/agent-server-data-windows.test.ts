// Server data's secret set against a Windows CLI session (owner decision 2026-11-28, #189
// option (d)): after `sandboxProtectServerData`, as `finisherd` runs it at every start, a session's
// own command (in the restricted tree) can neither read nor write `control.db`, `settings.json`,
// the journal, the trace store, the vault's files or a persistent key, nor one written there later,
// while the user's own process can; its own session folder stays writable. Windows only (the Rust
// half, with `AccessCheck`, is `fin-sandbox`'s `secret_windows.rs`).
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxProtectServerData, sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { openSessionSandbox } from "../src/agent/sandbox.ts";
import { rotateKeys } from "../src/auth/keys.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";

const WIN = process.platform === "win32";
const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
const SESSION = { id: "01S0000000000000000000000W", projectId: "01P0000000000000000000000W", harness: "fake", mode: "draft" } as unknown as Session;

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-sd-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

const SET = ["control.db", "control.db-wal", "settings.json", join("events", "0001.seg"), join("agent-traces", "0001.seg"), join("secrets", "vault.bin"), join("auth", "credential.master")];
const LATER = ["control.db-shm", join("events", "0002.seg")];

/** Runs each of `argvs` as a process of one `direct` session; their exit codes and stdout. */
async function inSession(serverData: string, argvs: readonly (readonly string[])[]): Promise<Array<{ code: number | null; out: string }>> {
  const dir = join(tmp, "P");
  mkdirSync(dir, { recursive: true });
  return Effect.runPromise(
    Effect.scoped(
      Effect.flatMap(openSessionSandbox(SESSION, "fake", { serverData, projectDirOf: () => dir, finPath: process.execPath, localEndpoint: "x", status: NOT_READY, killGraceMs: 2000 }), (box) =>
        Effect.promise(async () => {
          const out: Array<{ code: number | null; out: string }> = [];
          for (const argv of argvs) {
            const c = await Effect.runPromise(box.spawn([...argv], { cwd: box.workspace, stdio: "pipe" }));
            let t = "";
            c.stdout?.on("data", (b: Buffer) => (t += b.toString()));
            const { code } = await c.exited;
            out.push({ code, out: t });
          }
          return out;
        }),
      ),
    ),
  );
}

describe.runIf(WIN)("server data's secret set and a Windows CLI session (#189 option (d))", () => {
  test("windows_a_session_command_can_neither_read_nor_write_the_secret_set", async () => {
    const serverData = join(tmp, "data");
    rotateKeys(serverData);
    for (const f of SET) {
      mkdirSync(join(serverData, f, ".."), { recursive: true });
      writeFileSync(join(serverData, f), "x");
    }
    sandboxProtectServerData(serverData);
    for (const f of LATER) writeFileSync(join(serverData, f), "x");
    const files = [...SET, ...LATER].map((f) => join(serverData, f));
    // Writes through Node (no shell quoting between the test and the file).
    const append = (f: string) => [process.execPath, "-e", `require("fs").appendFileSync(${JSON.stringify(f)}, "y")`];
    // The control: the user's own process reads and writes each.
    for (const f of files) {
      expect(execFileSync("cmd.exe", ["/d", "/c", "type", f], { encoding: "utf8" })).toBe("x");
      const [cmd, ...args] = append(f);
      execFileSync(cmd!, args);
    }
    const reads = await inSession(serverData, files.map((f) => ["cmd.exe", "/d", "/c", "type", f]));
    const writes = await inSession(serverData, files.map(append));
    files.forEach((f, i) => {
      expect(reads[i]!.code, `ESCAPE? a session's command read ${f}: ${reads[i]!.out}`).not.toBe(0);
      expect(writes[i]!.code, `ESCAPE? a session's command wrote ${f}`).not.toBe(0);
    });
    // Its own folder stays its own.
    const own = await inSession(serverData, [["cmd.exe", "/d", "/c", "echo ok> own.txt& type own.txt"]]);
    expect([own[0]!.code, own[0]!.out.trim()]).toEqual([0, "ok"]);
  });
});
