// `presence.subscribe` and `presence.update` through the real chain (arch D50, #321; plan Task 7
// review fixes and the Q18 amendment): scopes, branch policy for drags only, server-authored agent
// presence, connections closing, and nothing of a state anywhere but the hub.
import { readFileSync } from "node:fs";
import type { FinError, PresenceItem, Principal, Scope } from "@finisher/contracts";
import { Effect, Exit, Fiber, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { withChain } from "../src/chain/chain.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { ConnectionRegistry, Connections } from "../src/connections.ts";
import type { Audit, AuditInput } from "../src/control/audit.ts";
import { presenceHandlers } from "../src/presence-rpc.ts";
import { LOCAL } from "../src/principal.ts";
import { codeOf } from "./support/chain-harness.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER = "01bbbbbbbbbbbbbbbbbbbbbbbb";
const MAIN = "br-main";
const FEAT = "br-feat";
const at = { generation: { incarnation: "i1", n: 0 }, rev: 2 };
const SENTINEL = "sentinel-c7f3a9";

const mcp = (id: string, scopes: Scope[], branches: "*" | string[] = "*", projects: string[] = [P]): Principal => ({ kind: "mcp", id, scopes, projects, branches, human: false });
const PEOPLE: Record<number, Principal> = {
  1: LOCAL, // a person; holds `branch.protected`
  2: LOCAL, // the same person's second window
  3: mcp("01reader00000000000000000a", ["server.read", "project.read"]), // read-only
  4: mcp("01writer00000000000000000a", ["server.read", "project.read", "project.write"], [FEAT]), // writes feat only
  5: { kind: "agent", id: "01agent000000000000000000a", scopes: ["server.read", "project.read", "project.write"], projects: [P], branches: "*", human: false },
  6: mcp("01other000000000000000000a", ["server.read", "project.read"], "*", [OTHER]), // another project
  7: mcp("01editor00000000000000000a", ["server.read", "project.read", "project.write"]), // writes any unprotected branch
};

const projects: ChainProjects = {
  isOpen: () => true,
  dirOf: () => undefined,
  resolveBranch: (_p, ref) => Effect.succeed(ref === "main" ? MAIN : ref === "feat" ? FEAT : ref),
  branches: () => Effect.succeed([]),
};

let audited: AuditInput[];
let every: ConnectionRegistry;
let connections: Connections;
let chained: Record<string, (p: unknown, o: unknown) => unknown>;

beforeEach(() => {
  audited = [];
  every = new ConnectionRegistry();
  connections = every.add(new Connections("socket", () => "/sd/run/fin.sock"));
  for (const [id, p] of Object.entries(PEOPLE)) {
    connections.attach(Number(id), { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(Number(id))!.principal = p;
  }
  const audit = { append: (e: AuditInput) => audited.push(e) } as unknown as Audit;
  const handlers = presenceHandlers({ guard: (_t, self) => self, connections, every, projects });
  chained = withChain(handlers, { connections, audit, projects, reviews: { item: () => undefined, protectedBranches: () => [MAIN] } }) as never;
});

afterEach(() => {
  for (const id of Object.keys(PEOPLE)) connections.close(Number(id));
});

const update = (client: number, state: Record<string, unknown>, branch = "main", projectId = P) =>
  Effect.runPromiseExit(chained["presence.update"]!({ projectId, branch, state }, { client: { id: client }, headers: {} }) as Effect.Effect<unknown, FinError>);
const accepted = async (client: number, state: Record<string, unknown>, branch = "main") => {
  const exit = await update(client, state, branch);
  if (!Exit.isSuccess(exit)) throw new Error(`refused: ${JSON.stringify(exit)}`);
  return exit.value as { accepted: boolean; reason?: string };
};

/** A live subscription of `client` collecting its items. */
function subscribe(client: number, projectId = P) {
  const got: PresenceItem[] = [];
  let failure: unknown;
  const stream = chained["presence.subscribe"]!({ projectId }, { client: { id: client }, headers: {} }) as Stream.Stream<PresenceItem, FinError>;
  const fiber = Effect.runFork(Stream.runForEach(stream, (i) => Effect.sync(() => void got.push(i))).pipe(Effect.catch((e) => Effect.sync(() => void (failure = e)))));
  return {
    got,
    get failure() {
      return failure;
    },
    stop: () => Effect.runPromise(Fiber.interrupt(fiber)),
  };
}

/** Lets the hub's wakes and the streams run, past one send interval. */
const settle = () => new Promise((r) => setTimeout(r, 80));
const view = { timeline: "tl1", playhead: { time: "3/2", rate: 1 }, selection: [{ kind: "item", id: "c1" }] };
const drag = (branch = "main") => ({ at, drag: { branch, ops: [{ op: "item.move", id: "c1", by: "1" }] } });

describe("authority", () => {
  test("view_state_with_read_scope_accepted", async () => {
    expect(await accepted(3, view)).toEqual({ accepted: true });
  });

  test("view_state_on_protected_branch_accepted", async () => {
    // `main` is protected and the reader holds no `branch.protected`: a view is no write.
    expect(await accepted(3, view, "main")).toEqual({ accepted: true });
    expect(await accepted(4, view, "main")).toEqual({ accepted: true });
  });

  test("drag_needs_write_scope", async () => {
    expect(codeOf(await update(3, drag("feat"), "feat"))).toBe("SCOPE_DENIED");
    expect(await accepted(4, drag("feat"), "feat")).toEqual({ accepted: true });
  });

  test("drag_on_unwritable_branch_refused", async () => {
    // Protected `main`: refused to a credential without `branch.protected`, taken from the person.
    expect(codeOf(await update(7, drag("main"), "main"))).toBe("BRANCH_PROTECTED");
    expect(await accepted(7, drag("feat"), "feat")).toEqual({ accepted: true });
    expect(await accepted(1, drag("main"), "main")).toEqual({ accepted: true });
    // Outside a branch-limited credential's branches.
    expect(codeOf(await update(4, drag("other"), "other"))).toBe("BRANCH_NOT_ALLOWED");
  });

  test("focus_only_state_refused_not_cleared", async () => {
    expect(await accepted(1, view)).toEqual({ accepted: true });
    expect(await accepted(1, { focus: { items: ["c1"] } })).toEqual({ accepted: false, reason: "serverAuthored" });
    const s = subscribe(2);
    await settle();
    expect(s.got.map((i) => i.type)).toEqual(["state"]);
    await s.stop();
  });

  test("own_state_not_echoed_over_the_rpc", async () => {
    expect(await accepted(1, view)).toEqual({ accepted: true });
    const mine = subscribe(1);
    const theirs = subscribe(2);
    await settle();
    expect(mine.got).toEqual([]);
    expect(theirs.got.map((i) => i.type)).toEqual(["state"]);
    await mine.stop();
    await theirs.stop();
  });

  test("agent_principal_update_refused", async () => {
    expect(await accepted(5, view)).toEqual({ accepted: false, reason: "serverAuthored" });
    const s = subscribe(1);
    await settle();
    expect(s.got).toEqual([]);
    await s.stop();
  });

  test("two_projects_do_not_see_each_other", async () => {
    // A principal without reach to the project neither publishes nor subscribes there.
    expect(codeOf(await update(6, view))).toBe("PROJECT_NOT_FOUND");
    await accepted(1, view);
    const s = subscribe(6, OTHER);
    await settle();
    expect(s.got).toEqual([]);
    const refused = subscribe(6, P);
    await settle();
    expect((refused.failure as FinError | undefined)?.code).toBe("PROJECT_NOT_FOUND");
    await s.stop();
  });
});

describe("delivery", () => {
  test("subscriber_gets_states_with_sender_and_age", async () => {
    await accepted(1, view);
    const s = subscribe(3);
    await settle();
    expect(s.got).toHaveLength(1);
    const item = s.got[0] as Extract<PresenceItem, { type: "state" }>;
    expect(item).toMatchObject({ type: "state", sender: { kind: "local", id: "local" }, branch: MAIN, state: view });
    expect(item.age).toBeGreaterThanOrEqual(0);
    // `focus` is server-authored: a client's is dropped.
    await settle();
    await accepted(1, { ...view, focus: { items: ["c9"] } });
    await settle();
    // Checked by field: a random connection id may hold "c9" as text.
    expect(s.got.some((i) => i.type === "state" && (i.state as { focus?: unknown }).focus !== undefined)).toBe(false);
    await s.stop();
  });

  test("two_windows_one_person_are_two_senders", async () => {
    await accepted(1, view);
    await accepted(2, view);
    const s = subscribe(3);
    await settle();
    expect(new Set(s.got.map((i) => (i as { connection: string }).connection)).size).toBe(2);
    await s.stop();
  });

  test("socket_close_emits_left", async () => {
    await accepted(1, view);
    const s = subscribe(3);
    await settle();
    connections.close(1);
    await settle();
    expect(s.got.map((i) => i.type)).toEqual(["state", "left"]);
    await s.stop();
  });

  test("revoked_credential_emits_left", async () => {
    await accepted(4, view, "feat");
    const s = subscribe(1);
    await settle();
    // Revocation ends the credential's connections (`closeWhere` → the protocol's finaliser).
    every.revoke(PEOPLE[4]!);
    expect(connections.revoked(4)).toBe(true);
    connections.close(4);
    await settle();
    expect(s.got.map((i) => i.type)).toEqual(["state", "left"]);
    // And it publishes nothing more: a revoked credential's live connection is refused, a closed one is gone.
    connections.attach(8, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(8)!.principal = PEOPLE[4]!;
    expect(codeOf(await update(8, view, "feat"))).toMatch(/^(CREDENTIAL_REVOKED|UNAUTHENTICATED)$/);
    expect(codeOf(await update(4, view, "feat"))).toBe("UNAUTHENTICATED");
    await s.stop();
  });
});

describe("nothing stored", () => {
  test("nothing_stored", async () => {
    const s = subscribe(3);
    for (let i = 0; i < 40; i++) {
      await update(1 + (i % 2), { timeline: "tl1", playhead: { time: String(i) }, selection: [{ kind: "item", id: SENTINEL }] });
      await update(4, drag("main"), "main"); // refused and audited: the denial names the RPC, never the state
    }
    await settle();
    expect(JSON.stringify(s.got)).toContain(SENTINEL);
    expect(audited.length).toBeGreaterThan(0);
    expect(audited.every((a) => (a.details as { rpc?: string }).rpc === "presence.update")).toBe(true);
    expect(JSON.stringify(audited)).not.toContain(SENTINEL);
    expect(JSON.stringify(audited)).not.toContain("item.move");
    // The hub and its handlers touch no file, store, audit or journal.
    for (const f of ["../src/presence.ts", "../src/presence-rpc.ts"]) {
      const src = readFileSync(new URL(f, import.meta.url), "utf8");
      // Type-only imports load nothing at run time; value imports may span lines, bare and
      // dynamic imports count too.
      const imports = [
        ...[...src.matchAll(/^import (?!type )[^;]*? from "([^"]+)";/gm)].map((m) => m[1]),
        ...[...src.matchAll(/^import "([^"]+)";/gm)].map((m) => m[1]),
        ...[...src.matchAll(/\bimport\(\s*"([^"]+)"\s*\)/g)].map((m) => m[1]),
      ];
      expect(imports.length, f).toBeGreaterThan(0);
      for (const i of imports) expect(i, f).toMatch(/^(node:crypto|@finisher\/contracts|effect|\.\/chain\/chain\.ts|\.\/connections\.ts|\.\/presence\.ts)$/);
    }
    await s.stop();
  });
});
