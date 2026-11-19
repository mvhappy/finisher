// The console's hello states its protocol range and checks the answer's version before anything
// else (arch D39, #299): a server of another version is "update needed", not a squatter.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { b64u } from "../src/auth/crypto.ts";
import { connectConsole } from "../src/console/client.ts";
import { SERVER_PROTOCOL } from "../src/protocol-range.ts";

const WIN = process.platform === "win32";

let tmp: string | undefined;
let server: Server | undefined;
afterEach(async () => {
  await new Promise<void>((r) => (server === undefined ? r() : server.close(() => r())));
  server = undefined;
  if (tmp !== undefined) rmSync(tmp, { recursive: true, force: true });
});

/** A fake server whose hello answers `value`; resolves the hello's payload. */
function fake(value: unknown): { serverData: string; seen: Promise<Record<string, unknown>> } {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-console-protocol-"));
  const serverData = join(tmp, "sd");
  mkdirSync(join(serverData, "auth"), { recursive: true });
  writeFileSync(join(serverData, "auth", "console.key"), `${b64u.encode(Buffer.alloc(32, 7))}\n`, { mode: 0o600 });
  const socket = join(tmp, "fin.sock");
  writeFileSync(join(serverData, "finisherd.json"), JSON.stringify({ socket, envId: "01env", protocolVersion: 2 }));
  let seenHello!: (p: Record<string, unknown>) => void;
  const seen = new Promise<Record<string, unknown>>((r) => (seenHello = r));
  server = createServer((c) => {
    let buf = "";
    c.on("data", (d) => {
      buf += d.toString();
      for (let i = buf.indexOf("\n"); i >= 0; i = buf.indexOf("\n")) {
        const frame = JSON.parse(buf.slice(0, i)) as { _tag: string; id?: string; tag?: string; payload?: Record<string, unknown> };
        buf = buf.slice(i + 1);
        if (frame._tag === "Request" && frame.tag === "server.hello") {
          seenHello(frame.payload ?? {});
          c.write(`${JSON.stringify({ _tag: "Exit", requestId: frame.id, exit: { _tag: "Success", value } })}\n`);
        }
      }
    });
  });
  server.listen(socket);
  return { serverData, seen };
}

describe.skipIf(WIN)("the console's hello", () => {
  test("console_hello_states_its_range_and_refuses_another_version_as_a_mismatch", async () => {
    const { serverData, seen } = fake({ protocolVersion: 3, serverVersion: "9", capabilities: [], protocol: { min: 3, max: 3 } });
    const error = await connectConsole(serverData).then(
      () => undefined,
      (e: unknown) => (e as { error?: { code?: string; details?: unknown; fix?: string } }).error,
    );
    expect((await seen).protocol).toEqual(SERVER_PROTOCOL);
    expect(error?.code).toBe("PROTOCOL_MISMATCH");
    expect(error?.details).toEqual({ server: 3, client: SERVER_PROTOCOL.max });
    expect(error?.fix).toMatch(/restart the Finisher server/i);
  });

  test("console_hello_without_a_version_is_a_mismatch_too", async () => {
    const { serverData } = fake({ serverVersion: "9", capabilities: [] });
    await expect(connectConsole(serverData)).rejects.toMatchObject({ error: { code: "PROTOCOL_MISMATCH", details: { server: null } } });
  });

  test("console_hello_whose_answer_is_not_an_object_is_a_mismatch", async () => {
    const { serverData } = fake(null);
    await expect(connectConsole(serverData)).rejects.toMatchObject({ error: { code: "PROTOCOL_MISMATCH", details: { server: null } } });
  });
});
