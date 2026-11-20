// Stream readers skip union and enum members they do not know (arch D39, #299): a newer server
// may send them on any stream, and an older reader must keep working.
import type { Node, PendingView, WatchItem } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { itemLine, nodeLine } from "../src/agent/console.ts";
import { Requests } from "../src/console/commands/pair.ts";

const pending = (pendingId: string) => ({ pendingId }) as unknown as PendingView;

describe("the console's stream readers", () => {
  test("pair_pending_unknown_kind_is_skipped", () => {
    const r = new Requests();
    r.take({ kind: "snapshot", pending: [pending("a")] } as never);
    // A kind this console does not know, even one naming the request, does not end it.
    r.take({ kind: "moved", pendingId: "a" } as never);
    r.take({ kind: "added", pending: pending("b") } as never);
    expect(r.next()?.view.pendingId).toBe("a");
    expect(r.next()?.view.pendingId).toBe("b");
    expect(r.next()).toBeUndefined();
    // The known end still drops a request.
    r.take({ kind: "added", pending: pending("c") } as never);
    r.take({ kind: "ended", pendingId: "c", state: "expired" } as never);
    expect(r.next()).toBeUndefined();
  });

  test("agent_watch_unknown_item_type_has_no_line", () => {
    expect(itemLine({ type: "presenceChanged", who: "x" } as unknown as WatchItem)).toBeUndefined();
    expect(itemLine({ type: "statusChanged", status: "idle" } as unknown as WatchItem)).toBe("-- idle");
  });

  test("agent_node_of_an_unknown_kind_is_shown_generically", () => {
    const n = { seq: 7, kind: "handoff", payload: { to: "b" } } as unknown as Node;
    expect(nodeLine(n)).toBe('#7 handoff  {"to":"b"}');
  });
});
