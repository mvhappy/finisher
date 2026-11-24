// `listSessions` (#587): every session of the project, `agent.session.list` paged through, not
// only its first page (the server's default is 50, its cap 200).
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { EvalServer } from "./server.ts";
import { listSessions } from "./session-list.ts";

const calls = vi.hoisted(() => ({ payloads: [] as unknown[], pages: {} as Record<string, { sessions: Array<{ id: string; parent?: string }>; next?: string }> }));

vi.mock("./server.ts", async (actual) => ({
  ...(await actual<typeof import("./server.ts")>()),
  consoleCall: vi.fn(async (_s: unknown, tag: string, payload: { cursor?: string }) => {
    if (tag !== "agent.session.list") throw new Error(`unexpected call ${tag}`);
    calls.payloads.push(payload);
    return calls.pages[payload.cursor ?? ""];
  }),
}));

const server = {} as EvalServer;
beforeEach(() => {
  calls.payloads = [];
  calls.pages = {};
});

describe("listSessions", () => {
  it("follows `next` until the last page, 200 a page", async () => {
    calls.pages = {
      "": { sessions: [{ id: "s5" }, { id: "s4", parent: "s3" }], next: "s4" },
      s4: { sessions: [{ id: "s3" }, { id: "s2", parent: "s1" }], next: "s2" },
      s2: { sessions: [{ id: "s1" }] },
    };
    expect(await listSessions(server, "p1")).toEqual([{ id: "s5" }, { id: "s4", parent: "s3" }, { id: "s3" }, { id: "s2", parent: "s1" }, { id: "s1" }]);
    expect(calls.payloads).toEqual([
      { projectId: "p1", limit: 200 },
      { projectId: "p1", limit: 200, cursor: "s4" },
      { projectId: "p1", limit: 200, cursor: "s2" },
    ]);
  });

  it("one call for a single page", async () => {
    calls.pages = { "": { sessions: [] } };
    expect(await listSessions(server, "p1")).toEqual([]);
    expect(calls.payloads).toHaveLength(1);
  });

  it("stops when a server repeats a cursor instead of paging forever", async () => {
    calls.pages = { "": { sessions: [{ id: "s2" }], next: "s2" }, s2: { sessions: [{ id: "s1" }], next: "s2" } };
    expect(await listSessions(server, "p1")).toEqual([{ id: "s2" }, { id: "s1" }]);
    expect(calls.payloads).toHaveLength(2);
  });
});
