// #511: `pluginRedactPaths`, the hook payload a plugin reads: every string outside the project is
// its file name; keys come back sorted; numbers keep their value; a text that is not JSON is
// INVALID_REQUEST.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { Engine, pluginCommandOutcome, pluginRedactPaths, pluginRedactProject } from "../index.js";

test("plugin_redact_paths_round_trip", () => {
  const out = pluginRedactPaths(JSON.stringify({ z: "/Users/x/a.mov", a: [0.1, 1e21, 9007199254740991, "../up/b.mov", "in/c.mov"], m: { k: "https://h/p/q.png" } }));
  expect(out).toBe(JSON.stringify({ a: [0.1, 1e21, 9007199254740991, "b.mov", "in/c.mov"], m: { k: "q.png" }, z: "a.mov" }));
  expect(JSON.parse(out).a[0]).toBe(0.1);
  expect(() => pluginRedactPaths("{nope")).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
});

test("plugin_redact_paths_in_text (#545): a path inside text, under a known root with spaces or by shape, is its file name", () => {
  const roots = ["/Users/My Name"];
  const out = JSON.parse(pluginRedactPaths(JSON.stringify({ text: "import /Users/My Name/a.mov, then /opt/m/c.mov and/or /cut" }), roots));
  expect(out).toEqual({ text: "import a.mov, then c.mov and/or /cut" });
  // Without roots only the shape scan runs: the space ends the path.
  expect(JSON.parse(pluginRedactPaths(JSON.stringify({ text: "import /Users/My Name/a.mov" }))).text).toBe("import My Name/a.mov");
});

test("plugin_redact_project_text (#545): text positions lose the host's folders, and text written back as read is restored", () => {
  const roots = ["/Users/My Name"];
  const track = { id: "t1", kind: "video", name: "/Users/My Name", items: [] };
  const timeline = { id: "tl1", name: "From /Users/My Name/plan.txt", rate: "30", resolution: { width: 1080, height: 1920 }, tracks: [track] };
  const json = JSON.stringify({ id: "p1", name: "Demo", schemaVersion: 10, rate: "30", timelines: [timeline], assets: {} });
  const seen = pluginRedactProject(json, roots);
  const read = JSON.parse(seen);
  expect(read.timelines[0].name).toBe("From plan.txt");
  expect(read.timelines[0].tracks[0].name).toBe("<folder>");
  // Without roots (backwards compatible), only the shape scan: the space ends the run.
  expect(JSON.parse(pluginRedactProject(json)).timelines[0].name).toBe("From My Name/plan.txt");
  const out = { kind: "tx", ops: [{ op: "timeline.set", timeline: "tl1", path: "name", value: "From plan.txt" }] };
  const fields = { txId: "01jd0000000000000000000009", author: "user:a", branch: "main", baseRev: 0, via: { plugin: "acme.tools", command: "rename" } };
  const restored = pluginCommandOutcome(json, out, fields, seen);
  expect(restored.ok && restored.kind === "tx" && restored.tx.ops[0]).toMatchObject({ value: "From /Users/My Name/plan.txt" });
  const kept = pluginCommandOutcome(json, out, fields);
  expect(kept.ok && kept.kind === "tx" && kept.tx.ops[0]).toMatchObject({ value: "From plan.txt" });
});

test("plugin_redact_project_floor (#725): a plugin reads the project with the reader floor snapshot.get serves", async () => {
  const tmp = mkdtempSync(join(tmpdir(), "fin-node-floor-"));
  try {
    const e = await Engine.create(tmp, join(tmp, "p"), "Floor", "30");
    const served = JSON.parse(await e.snapshot("main")).project as Record<string, unknown>;
    await e.close();
    const seen = JSON.parse(pluginRedactProject(JSON.stringify(served))) as Record<string, unknown>;
    // Both through fin-store's `served_project`: the key and its value (omitted when the floor
    // is the version) cannot differ, and nothing else does for a project with no host path.
    expect(seen.minModelSchemaVersion).toBe(served.minModelSchemaVersion);
    expect(seen).toEqual(served);
  } finally {
    rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
});
