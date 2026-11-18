// The server's own session metadata as the overlap rule's session roots (review 7D codexo-15 S2):
// `SessionTree.live()` names every session that has not ended with its project, the sessions whose
// folders an agent can write, so the roots never come from a listing that could truncate.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { openControlStore } from "../src/control/db.ts";
import { P1 } from "./support/agent-journal.ts";

let tmp: string;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "agent-session-roots-"));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

test("live() lists every session that has not ended, with its project", async () => {
  const dir = join(tmp, "journal");
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const clock = manualClock(Date.now());
  const control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  try {
    const store = new AgentStore(control, dir, clock, systemIds(clock));
    const base: Omit<NewSession, "id"> = {
      projectId: P1,
      harness: "builtin",
      provider: "openrouter",
      model: "anthropic/claude-sonnet-5.5",
      weights: "closed",
      role: "editor",
      mode: "draft",
      rootBranch: "br1",
      base: { branch: "main", seq: 1 },
      budget: {},
      createdBy: { principal: { kind: "local", id: "local" } },
    };
    const a = await store.createSession({ ...base, id: systemIds(clock).ulid() });
    const b = await store.createSession({ ...base, id: systemIds(clock).ulid(), rootBranch: "br2" });
    control.db.prepare("UPDATE sessions SET status = 'ended' WHERE id = ?").run(b.id);
    expect(store.tree.live()).toEqual([{ id: a.id, projectId: P1 }]);
  } finally {
    await control.close();
  }
});
