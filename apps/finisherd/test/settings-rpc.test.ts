// `settings.write server.remote` from a device on the remote listener (CTRL-3 and its review):
// the deferred apply waits for its own request's reply, and every write, apply and rollback is
// serialised, so a deferred apply or its rollback never overwrites a newer write. A fake
// listener records what it runs; the file is real.
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { Audit } from "../src/control/audit.ts";
import type { RemoteListener } from "../src/net/remote.ts";
import type { RemoteConfig } from "../src/net/server-settings.ts";
import { settingsHandlers } from "../src/net/settings-rpc.ts";
import { ServerStartError } from "../src/config.ts";

let tmp: string;
let serverData: string;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-settings-rpc-"));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const TLS = { mode: "selfSigned" } as const;
const remoteValue = (port: number, origins?: string[]) => ({ enabled: true, listen: `127.0.0.1:${port}`, tls: TLS, ...(origins === undefined ? {} : { origins }) });

/** A listener that runs whatever it is given, failing a listen on `failPort`. */
function fakeListener(initial: RemoteConfig, failPort?: number) {
  let running: RemoteConfig | undefined = initial;
  const applied: Array<RemoteConfig | undefined> = [];
  const remote = {
    config: () => running,
    apply: (config: RemoteConfig | undefined) =>
      Effect.suspend(() => {
        applied.push(config);
        if (config !== undefined && failPort !== undefined && config.listen.endsWith(`:${failPort}`)) {
          running = undefined;
          return Effect.fail(new ServerStartError("SERVER_START_FAILED", "the remote listener cannot listen", {}));
        }
        running = config;
        return Effect.void;
      }),
    noteStartFailure: () => {},
  } as unknown as RemoteListener;
  return { remote, applied, running: () => running };
}

/** The handlers of one transport; `hooks` holds each after-reply callback with its request id. */
function handlersOn(remote: RemoteListener, transport: "wss" | "socket") {
  const hooks: Array<{ clientId: number; requestId: string | undefined; f: () => void }> = [];
  const audit = { append() {} } as unknown as Audit;
  const h = settingsHandlers({
    guard: (_tag, self) => self,
    serverData,
    remote,
    audit,
    env: {},
    transport,
    afterReply: (clientId, requestId?: string) => (f) => void hooks.push({ clientId, requestId, f }),
  });
  const write = (value: unknown, requestId: string) =>
    Effect.runPromise(Effect.result(h["settings.write"]({ path: "server.remote", value }, { client: { id: 1 }, requestId })));
  return { write, hooks };
}

const fileRemote = () => (JSON.parse(readFileSync(join(serverData, "settings.json"), "utf8")) as { server: { remote: unknown } }).server.remote;
const settle = () => new Promise((r) => setTimeout(r, 30));
const START: RemoteConfig = { listen: "127.0.0.1:1000", tls: TLS, source: "settings" };

describe("settings.write server.remote over the remote listener", () => {
  test("the deferred apply is bound to its own request's reply", async () => {
    const l = fakeListener(START);
    const a = handlersOn(l.remote, "wss");
    const r = await a.write(remoteValue(2000), "41");
    expect(r._tag).toBe("Success");
    expect(a.hooks.map((x) => x.requestId)).toEqual(["41"]);
    // Nothing applied before that reply was written.
    expect(l.applied).toEqual([]);
    a.hooks[0]!.f();
    await settle();
    expect(l.running()?.listen).toBe("127.0.0.1:2000");
  });

  test("a write that comes while a deferred apply waits runs after it, never under it", async () => {
    const l = fakeListener(START);
    const a = handlersOn(l.remote, "wss");
    const b = handlersOn(l.remote, "socket");
    expect((await a.write(remoteValue(2000), "1"))._tag).toBe("Success");
    // B (the console) changes the origins while A's restart waits for A's reply.
    const second = b.write(remoteValue(2000, ["https://app.example.test"]), "1");
    await settle();
    a.hooks[0]!.f();
    expect((await second)._tag).toBe("Success");
    await settle();
    // B's origins hold, in the listener and in the file.
    expect(l.running()).toMatchObject({ listen: "127.0.0.1:2000", origins: ["https://app.example.test"] });
    expect(fileRemote()).toMatchObject({ origins: ["https://app.example.test"] });
  });

  test("a deferred apply that fails rolls back before a newer write, which then stands", async () => {
    const l = fakeListener(START, 3000);
    const a = handlersOn(l.remote, "wss");
    const b = handlersOn(l.remote, "socket");
    expect((await a.write(remoteValue(3000), "1"))._tag).toBe("Success");
    const second = b.write(remoteValue(1000, ["https://app.example.test"]), "1");
    await settle();
    a.hooks[0]!.f();
    const got = await second;
    expect(got._tag === "Failure" ? (got.failure as FinError).code : "ok").toBe("ok");
    await settle();
    expect(fileRemote()).toMatchObject({ listen: "127.0.0.1:1000", origins: ["https://app.example.test"] });
    expect(l.running()).toMatchObject({ listen: "127.0.0.1:1000", origins: ["https://app.example.test"] });
  });
});
