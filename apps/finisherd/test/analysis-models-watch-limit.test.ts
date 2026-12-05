// `models.watch`'s per-principal bound (#12): `MODEL_WATCHES_MAX` open streams per principal, a
// count of their own; the next is `TOO_MANY_WATCHES {limit}`. A slot comes back on every end: an
// interrupt, a failure (a defect, `WATCH_LAGGING`) and a dropped connection (over the real socket).
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, MODEL_WATCHES_MAX, type ModelWatchEvent, type Principal, WATCH_BUFFER } from "@finisher/contracts";
import { Effect, Exit, Fiber, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { modelHandlers } from "../src/analysis/models-rpc.ts";
import type { ModelManager } from "../src/analysis/models.ts";
import { modelRpcs } from "../src/analysis/wiring.ts";
import { CallSlots } from "../src/call-slots.ts";
import { withChain } from "../src/chain/chain.ts";
import { Connections } from "../src/connections.ts";
import type { Audit } from "../src/control/audit.ts";
import { openControlStore, type ControlStore } from "../src/control/db.ts";
import { serve, StderrLogger } from "../src/server.ts";
import "../src/plugins/tables.ts";
import { LOCAL } from "../src/principal.ts";
import { connectProved, type Exit as WireExit, type NdjsonClient, type ServerInfo } from "./support/ndjson-client.ts";

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-models-watch-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const AGENT: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: ["server.read"], projects: "*", branches: "*", human: false };
const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };

const failureOf = (exit: Exit.Exit<unknown, FinError>): FinError | undefined =>
  Exit.isSuccess(exit) ? undefined : (Exit.findErrorOption(exit) as { value?: FinError }).value;

async function until(f: () => boolean, what: string, ms = 20_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

describe("in process", () => {
  let control: ControlStore;
  beforeEach(() => {
    mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
    control = openControlStore(join(tmp, "sd"), { serverId: "sid-test", checkpoint: false });
  });
  afterEach(async () => {
    await control.close();
  });

  /** The server's `models.*` handlers (the lazy manager over the control store) behind the chain. */
  function chained(slots: CallSlots) {
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    const audit = { append: () => {} } as unknown as Audit;
    const handlers = modelRpcs({ serverData: join(tmp, "sd"), db: control.db, guard: (_t, e) => e, slots });
    const rpcs = withChain(handlers as never, { connections, projects, audit } as never) as unknown as Record<string, (p: unknown, o: unknown) => unknown>;
    let next = 1;
    return (p: Principal) => {
      const id = next++;
      connections.attach(id, { close() {}, closeAfterReply() {}, terminate() {} });
      connections.get(id)!.principal = p;
      return () => rpcs["models.watch"]!({}, { client: { id }, headers: {} }) as Stream.Stream<ModelWatchEvent, FinError>;
    };
  }

  test("a_principal_holds_at_most_MODEL_WATCHES_MAX_streams_and_each_end_frees_one", async () => {
    const slots = new CallSlots(MODEL_WATCHES_MAX, "models.watch streams");
    const as = chained(slots);
    const local = as(LOCAL);
    const open = Array.from({ length: MODEL_WATCHES_MAX }, () => Effect.runFork(Stream.runDrain(local())));
    await until(() => slots.open(LOCAL) === MODEL_WATCHES_MAX, "every stream to hold its slot");
    const refused = failureOf(await Effect.runPromiseExit(Stream.runDrain(local())));
    expect(refused).toMatchObject({ code: "TOO_MANY_WATCHES", details: { limit: MODEL_WATCHES_MAX } });
    expect(refused?.message).toContain("models.watch");
    // A refused stream holds no slot.
    expect(slots.open(LOCAL)).toBe(MODEL_WATCHES_MAX);
    // Another principal has its own bound.
    const agent = Effect.runFork(Stream.runDrain(as(AGENT)()));
    await until(() => slots.open(AGENT) === 1, "the agent's stream");
    // Closing one stream frees its slot for the next.
    await Effect.runPromise(Fiber.interrupt(open.pop()!));
    expect(slots.open(LOCAL)).toBe(MODEL_WATCHES_MAX - 1);
    open.push(Effect.runFork(Stream.runDrain(local())));
    await until(() => slots.open(LOCAL) === MODEL_WATCHES_MAX, "the replacement stream");
    for (const f of [...open, agent]) await Effect.runPromise(Fiber.interrupt(f));
    expect(slots.open(LOCAL)).toBe(0);
    expect(slots.open(AGENT)).toBe(0);
  });
});

describe("failures give the slot back", () => {
  const P = LOCAL;
  const opts = { guard: () => {}, principal: P, facts: {} };

  test("a_defect_in_the_watch", async () => {
    const slots = new CallSlots(1, "models.watch streams");
    const manager = {
      watch: () => {
        throw new Error("boom");
      },
    } as unknown as ModelManager;
    const h = modelHandlers({ manager, guard: (_t, e) => e, slots });
    expect(failureOf(await Effect.runPromiseExit(Stream.runDrain(h["models.watch"]({}, opts))))?.code).toBe("INTERNAL");
    expect(slots.open(P)).toBe(0);
  });

  test("a_lagging_watcher", async () => {
    const slots = new CallSlots(1, "models.watch streams");
    // More events at once than the watcher's buffer, after it subscribed (as the manager emits):
    // it ends `WATCH_LAGGING`.
    const manager = {
      watch: (f: (e: ModelWatchEvent) => void) => {
        const t = setTimeout(() => {
          for (let i = 0; i <= WATCH_BUFFER + 1; i++) f({ event: "state", sha256: "a".repeat(64), id: "vad", bytes: 1, state: "fetching", received: i });
        }, 0);
        return () => clearTimeout(t);
      },
    } as unknown as ModelManager;
    const h = modelHandlers({ manager, guard: (_t, e) => e, slots });
    expect(failureOf(await Effect.runPromiseExit(Stream.runDrain(h["models.watch"]({}, opts))))?.code).toBe("WATCH_LAGGING");
    expect(slots.open(P)).toBe(0);
    // ... so the principal may watch again.
    const again = Effect.runFork(Stream.runDrain(h["models.watch"]({}, opts)));
    await until(() => slots.open(P) === 1, "the next watch");
    await Effect.runPromise(Fiber.interrupt(again));
  });
});

describe("over the socket", () => {
  let fiber: Fiber.Fiber<unknown, unknown> | undefined;
  let server: { info: ServerInfo; serverData: string };
  const sockets: NdjsonClient[] = [];

  beforeEach(async () => {
    const serverData = join(tmp, "sd");
    mkdirSync(serverData, { mode: 0o700 });
    let ready!: (i: ServerInfo) => void;
    const info = new Promise<ServerInfo>((r) => (ready = r));
    fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
    server = { info: await info, serverData };
  });
  afterEach(async () => {
    for (const c of sockets.splice(0)) await c.close();
    if (fiber !== undefined) await Effect.runPromise(Fiber.interrupt(fiber));
    fiber = undefined;
  });

  async function socket(): Promise<NdjsonClient> {
    const c = await connectProved(server);
    sockets.push(c);
    return c;
  }

  const code = (e: WireExit) => (e.ok ? undefined : e.error.code);

  /** `n` watches on `c` at once: how many were refused `TOO_MANY_WATCHES`, once one was and the rest have had a round trip to be. */
  async function refusals(c: NdjsonClient, n: number): Promise<number> {
    let refused = 0;
    let other: WireExit | undefined;
    for (let i = 0; i < n; i++) {
      void c.stream("models.watch", {}, () => {}).done.then((e) => {
        if (code(e) === "TOO_MANY_WATCHES") refused++;
        else other = e;
      });
    }
    await until(() => refused > 0 || other !== undefined, "a refusal");
    expect(other, "no stream ends otherwise").toBeUndefined();
    // A later call's answer: the server read every watch before it (one connection's requests are
    // read in order), so the refusals of those watches have had their turn.
    expect(code(await c.call("models.list", {}))).toBeUndefined();
    return refused;
  }

  // The server's own wiring, so its default bound too.
  test("a_dropped_connection_frees_its_slots", async () => {
    // The (MODEL_WATCHES_MAX + 1)th is refused: the connection holds every slot of `local`'s.
    const first = await socket();
    expect(await refusals(first, MODEL_WATCHES_MAX + 1)).toBe(1);
    // A second connection of the same principal shares that bound.
    const second = await socket();
    expect(await refusals(second, 1)).toBe(1);
    await second.close();
    // Dropping the first gives its slots back (once the server has seen it go).
    await first.close();
    sockets.splice(0);
    let n = 0;
    for (const deadline = Date.now() + 20_000; Date.now() < deadline; ) {
      const c = await socket();
      n = await refusals(c, MODEL_WATCHES_MAX + 1);
      if (n === 1) break;
      await c.close();
      sockets.splice(sockets.indexOf(c), 1);
      await new Promise((r) => setTimeout(r, 100));
    }
    expect(n, "a fresh connection holds every slot again, and no more").toBe(1);
  }, 60_000);
});
