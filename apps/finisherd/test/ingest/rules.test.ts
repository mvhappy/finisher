// Remote ingest, Task 1 (plan 2026-11-28-remote-ingest, Decision 5): the chain refuses every
// `ingest.*` call from a principal that is not a paired device with `SCOPE_DENIED`, whatever
// scopes it holds (the console holds `project.ingest` too); and `server.hello` does not list
// the RPCs until Task 8's sweeper lands (a client shows import once `ingest.begin` is listed, and
// without the sweeper an abandoned session never expires).
import { type FinError, type FinRpcTag, type Principal, SCOPES } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
import { authorize } from "../../src/chain/authorize.ts";
import type { ChainProjects } from "../../src/chain/resolve.ts";
import { UNBUILT_RPCS } from "../../src/ingest/rpc.ts";
import { CONSOLE, LOCAL } from "../../src/principal.ts";
import { CAPABILITIES, RPC_TAGS } from "../../src/server-rpc.ts";

const TAGS: ReadonlyArray<FinRpcTag> = ["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"];
const projects: ChainProjects = { isOpen: () => true } as unknown as ChainProjects;
const resolved = { payload: {}, projects: [], paths: [], probePaths: [], facts: {} };
const all = (p: Principal): Principal => ({ ...p, scopes: [...SCOPES] });
const AGENT: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: [...SCOPES], projects: "*", branches: "*", human: false };
const DEVICE: Principal = { kind: "device", id: "01device00000000000000000a", scopes: [...SCOPES], projects: "*", branches: "*", human: true };

const run = (tag: FinRpcTag, p: Principal) => Effect.runPromiseExit(authorize(tag, p, {}, resolved, projects));

describe("ingest.* is for paired devices only (Decision 5)", () => {
  test("console_local_and_agent_principals_are_scope_denied", async () => {
    for (const tag of TAGS) {
      for (const p of [all(CONSOLE), all(LOCAL), AGENT]) {
        const exit = await run(tag, p);
        expect(Exit.isFailure(exit), `${tag} × ${p.kind}`).toBe(true);
        const error = (Exit.findErrorOption(exit) as { value?: FinError }).value;
        expect(error, `${tag} × ${p.kind}`).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind", principal: p.kind, allowed: ["device"] } });
        expect(error?.fix, tag).toMatch(/paired device/);
      }
    }
  });

  test("a_paired_device_passes_the_rule", async () => {
    for (const tag of TAGS) expect(Exit.isSuccess(await run(tag, DEVICE)), tag).toBe(true);
  });
});

describe("server.hello capabilities", () => {
  test("the_unbuilt_ingest_rpcs_are_not_advertised", () => {
    expect([...UNBUILT_RPCS].sort()).toEqual([...TAGS].sort());
    for (const tag of TAGS) {
      expect(RPC_TAGS, tag).toContain(tag);
      expect(CAPABILITIES, tag).not.toContain(tag);
    }
    expect(CAPABILITIES).toContain("server.hello");
  });
});
