// `routeEngineEvent`: a subtree read-only change (U2 stage 2, spec 4 §4.9.2) reaches
// `project.events` as it came.
import { expect, test } from "vitest";
import { routeEngineEvent } from "../src/engine-events.ts";
import type { Hubs } from "../src/hubs.ts";
import type { OpenProject } from "../src/open-project.ts";

test("readOnlyChanged is published as a project event", () => {
  const published: unknown[] = [];
  const hubs = { publishEvent: (_id: string, e: unknown) => published.push(e) } as unknown as Hubs;
  const p = { engine: { projectId: "p1" }, epoch: 3 } as unknown as OpenProject;
  const event = { type: "readOnlyChanged", branches: ["br1", "main"] };
  routeEngineEvent(hubs, p, JSON.stringify(event), 5, () => {
    throw new Error("not evicted");
  });
  expect(published).toEqual([{ event, source: 3, seq: 5 }]);
});
