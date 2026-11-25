// The presence contract (arch D50, #321; Q18 amendment): state bounds, the open reader side, and
// the two rules.
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import {
  PRESENCE_DRAG_OPS_MAX,
  PRESENCE_SELECTION_MAX,
  PRESENCE_STATE_MAX_BYTES,
  PresenceItem,
  PresenceState,
  PresenceUpdatePayload,
  requiredScopes,
  ruleOf,
  STREAM_RPCS,
  TARGET_RPCS,
  WRITE_RPCS,
} from "./index.ts";

const state = Schema.decodeUnknownSync(PresenceState);
const update = Schema.decodeUnknownSync(PresenceUpdatePayload);
const item = Schema.decodeUnknownSync(PresenceItem);
const at = { generation: { incarnation: "i1", n: 0 }, rev: 4 };
const drag = (n = 1, branch = "main") => ({ branch, ops: Array.from({ length: n }, (_, i) => ({ op: "item.move", id: `c${i}`, by: "1" })) });

describe("state", () => {
  test("view_state_without_at_accepted", () => {
    const s = { timeline: "tl1", playhead: { time: "5/2", rate: 1 }, selection: [{ kind: "item", id: "c1" }] };
    expect(state(s)).toEqual(s);
    expect(state({})).toEqual({});
  });

  test("unknown_fields_tolerated", () => {
    expect(state({ timeline: "tl1", zoom: 3 })).toEqual({ timeline: "tl1" });
  });

  test("playhead_needs_timeline", () => {
    expect(() => state({ playhead: { time: "1" } })).toThrow(/timeline/);
    expect(state({ timeline: "tl1", playhead: { time: "1" } })).toEqual({ timeline: "tl1", playhead: { time: "1" } });
  });

  test("playhead_rate_bounds", () => {
    for (const rate of [0, 17, -17, Number.NaN, Number.POSITIVE_INFINITY]) expect(() => state({ timeline: "t", playhead: { time: "1", rate } }), String(rate)).toThrow();
    for (const rate of [16, -16, 0.25, -1]) expect(state({ timeline: "t", playhead: { time: "1", rate } }).playhead?.rate).toBe(rate);
    // A negative time is refused; a malformed one too.
    expect(() => state({ timeline: "t", playhead: { time: "-1" } })).toThrow();
    expect(() => state({ timeline: "t", playhead: { time: "1.5" } })).toThrow();
  });

  test("selection_over_64_refused", () => {
    const many = Array.from({ length: PRESENCE_SELECTION_MAX + 1 }, (_, i) => ({ kind: "item", id: `c${i}` }));
    expect(() => state({ selection: many })).toThrow();
    expect(state({ selection: many.slice(1), selectionTotal: 300 }).selectionTotal).toBe(300);
    // A total smaller than what was sent, or without a selection, is malformed.
    expect(() => state({ selection: many.slice(0, 3), selectionTotal: 2 })).toThrow();
    expect(() => state({ selectionTotal: 2 })).toThrow();
    // Requests take the known kinds only.
    expect(() => state({ selection: [{ kind: "effect", id: "e1" }] })).toThrow();
  });

  test("drag_without_at_refused", () => {
    expect(() => state({ drag: drag() })).toThrow(/at/);
    expect(state({ at, drag: drag() }).drag?.ops[0]).toEqual({ op: "item.move", id: "c0", by: "1" });
  });

  test("drag_ops_over_16_refused", () => {
    expect(() => state({ at, drag: drag(PRESENCE_DRAG_OPS_MAX + 1) })).toThrow();
    expect(state({ at, drag: drag(PRESENCE_DRAG_OPS_MAX) }).drag?.ops).toHaveLength(PRESENCE_DRAG_OPS_MAX);
    expect(() => state({ at, drag: { branch: "main", ops: [{ id: "no-op-name" }] } })).toThrow();
    expect(() => state({ at, drag: { branch: "main", ops: ["item.move"] } })).toThrow();
  });

  test("state_size_bounded", () => {
    const big = { at, drag: { branch: "main", ops: [{ op: "x", pad: "a".repeat(PRESENCE_STATE_MAX_BYTES) }] } };
    expect(() => state(big)).toThrow(/bytes/);
  });

  test("state_size_counts_utf8_bytes", () => {
    // Under the bound in characters, over it in bytes (three bytes each).
    const wide = { timeline: "t", selection: [{ kind: "item", id: "c1" }], pad: "x" };
    const big = { at, drag: { branch: "main", ops: [{ op: "x", pad: "\u20ac".repeat(PRESENCE_STATE_MAX_BYTES / 2) }] } };
    expect(JSON.stringify(big).length).toBeLessThan(PRESENCE_STATE_MAX_BYTES);
    expect(() => state(big)).toThrow(/bytes/);
    expect(state(wide)).toMatchObject({ timeline: "t" });
  });

  test("drag_branch_must_equal_branch", () => {
    expect(update({ projectId: "p", branch: "main", state: { at, drag: drag(1, "main") } }).branch).toBe("main");
    expect(() => update({ projectId: "p", branch: "main", state: { at, drag: drag(1, "feature") } })).toThrow(/drag/);
  });
});

describe("items (readers, D39)", () => {
  // On the wire (#571): the sender's `subjectId`, the item's `presence`, the state's `seen` and `speed`.
  const sender = { kind: "local", id: "local", subjectId: "owner" };
  const decoded = { kind: "local", id: "local", subject: "owner" };
  test("state_and_left_items_decode", () => {
    const state = { timeline: "t", selection: [{ kind: "item", id: "c1" }] };
    const s = { type: "state", sender, connection: "c1", branch: "b1", age: 12, presence: state };
    expect(item(s)).toEqual({ type: "state", sender: decoded, connection: "c1", branch: "b1", age: 12, state });
    expect(item({ type: "left", sender, connection: "c1" })).toEqual({ type: "left", sender: decoded, connection: "c1" });
  });

  test("reader_tolerates_values_past_the_writer_bounds", () => {
    // A newer server may widen a bound: an older reader still takes the item.
    const wider = {
      playhead: { time: "1.5", speed: 32 },
      timeline: "t",
      selection: Array.from({ length: PRESENCE_SELECTION_MAX + 1 }, (_, i) => ({ kind: "item", id: `c${i}` })),
      focus: { items: ["a"], why: "new" },
      drag: { branch: "b1", ops: Array.from({ length: PRESENCE_DRAG_OPS_MAX + 1 }, () => ({ op: "x" })) },
    };
    const s = item({ type: "state", sender, connection: "c1", branch: "b1", age: 0, presence: wider });
    expect(s).toMatchObject({ type: "state", state: { playhead: { rate: 32 }, focus: { items: ["a"] } } });
  });

  test("unknown_type_kind_and_fields_skipped_not_refused", () => {
    expect(item({ type: "cursor", x: 1 })).toEqual({ type: "cursor", x: 1 });
    const s = item({ type: "state", sender, connection: "c1", branch: "b1", age: 0, presence: { selection: [{ kind: "effect", id: "e1" }], laser: { x: 1 } } });
    expect(s).toMatchObject({ state: { selection: [{ kind: "effect", id: "e1" }] } });
  });
});

describe("rules", () => {
  test("presence_rows", () => {
    expect(ruleOf("presence.subscribe")).toMatchObject({ scopes: ["project.read"], resolve: ["project"] });
    expect(ruleOf("presence.update")).toMatchObject({ scopes: ["project.read"], resolve: ["project", "branch"], targets: ["state.drag.branch"] });
    expect(STREAM_RPCS).toContain("presence.subscribe");
  });

  test("not_in_write_rpcs", () => {
    expect(WRITE_RPCS.has("presence.update")).toBe(false);
    expect(WRITE_RPCS.has("presence.subscribe")).toBe(false);
    expect(TARGET_RPCS.has("presence.update")).toBe(true);
  });

  test("drag_escalates_to_project_write", () => {
    expect(requiredScopes("presence.update", { projectId: "p", branch: "main", state: { timeline: "t" } })).toEqual(["project.read"]);
    expect(requiredScopes("presence.update", { projectId: "p", branch: "main", state: { at, drag: drag() } })).toEqual(["project.read", "project.write"]);
  });
});
