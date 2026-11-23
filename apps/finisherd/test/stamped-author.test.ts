// The author the server stamps (D3, #339): one rule for the chain's stamp, `auth.whoami`'s
// `author` and a plugin command's tx (`chain/policy.ts` `stampedAuthor`). Arch D44 (#309): every
// author the server chooses for a non-person has a reserved kind (its own undo stack), a device's
// does not (the owner's), and a person's principal may send none (`chain/client-via.ts`).
import { readFileSync } from "node:fs";
import type { Principal } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { sessionAuthor } from "../src/agent/reach.ts";
import { isReservedAuthor, RESERVED_AUTHOR_KINDS, withoutClientVia } from "../src/chain/client-via.ts";
import { authorOf, stampedAuthor, whoamiAuthor } from "../src/chain/policy.ts";
import { policyCaller } from "../src/reviews/auto-merge.ts";

const p = (kind: string, id = "x1"): Principal => ({ kind, id, scopes: [], projects: "*", branches: "*", human: false }) as unknown as Principal;

describe("stampedAuthor", () => {
  test("every credential principal is stamped; a person's fin and the console keep what they send", () => {
    for (const kind of ["agent", "mcp", "device", "plugin"]) expect(stampedAuthor(p(kind))).toBe(`${kind}:x1`);
    for (const kind of ["local", "console"]) expect(stampedAuthor(p(kind))).toBeUndefined();
  });

  test("the runtime's own author (an agent session's) wins, only for a stamped principal", () => {
    const hooks = { authorOf: (q: Principal) => (q.kind === "agent" ? `agent:editor:${q.id}` : undefined) };
    expect(stampedAuthor(p("agent"), hooks)).toBe("agent:editor:x1");
    expect(stampedAuthor(p("mcp"), hooks)).toBe("mcp:x1");
    expect(stampedAuthor(p("local"), { authorOf: () => "nobody" })).toBeUndefined();
  });

  test("auth.whoami's field: present only when stamped", () => {
    expect(whoamiAuthor(p("mcp"))).toEqual({ author: "mcp:x1" });
    expect(whoamiAuthor(p("local"))).toEqual({});
  });
});

describe("reserved authors (arch D44)", () => {
  test("the kinds are fin-core's RESERVED_AUTHOR_KINDS", () => {
    const src = readFileSync(new URL("../../../crates/fin-core/src/history/stack_key.rs", import.meta.url), "utf8");
    const list = /RESERVED_AUTHOR_KINDS: \[&str; \d+\] = \[([^\]]*)\]/.exec(src)?.[1];
    expect(list?.split(",").map((k) => k.trim().replace(/"/g, ""))).toEqual([...RESERVED_AUTHOR_KINDS]);
  });

  test("isReservedAuthor matches the kind exactly, before the first colon", () => {
    for (const a of ["agent:editor:s1", "mcp:m1", "plugin:p", "policy:autoMerge", "system:x", "agent:"]) expect(isReservedAuthor(a), a).toBe(true);
    for (const a of ["fin", "alice", "agent", "device:d1", "agents:x", "local:local", "Agent:x", ":agent"]) expect(isReservedAuthor(a), a).toBe(false);
  });

  test("every author the server chooses for a non-person is reserved; a device's is a person's", () => {
    const actor = { kind: "policy", policy: "autoMerge", enabledBy: "console" } as unknown as Parameters<typeof policyCaller>[0];
    const chosen = [
      sessionAuthor({ role: "editor", id: "01sess" }),
      policyCaller(actor, {}, undefined).author,
      ...["agent", "mcp", "plugin"].map((k) => stampedAuthor(p(k))!),
      ...["agent", "mcp", "plugin"].map((k) => authorOf(p(k))),
    ];
    for (const a of chosen) expect(isReservedAuthor(a), a).toBe(true);
    expect(isReservedAuthor(stampedAuthor(p("device"))!)).toBe(false);
  });

  test("a client's stack and subject never reach the store", () => {
    const tx = { txId: "t", author: "fin", via: { plugin: "p", command: "c" }, stack: "agent:editor:s1", subject: "owner", ops: [] };
    expect(withoutClientVia("tx.commit", { projectId: "p", tx })).toEqual({ projectId: "p", tx: { txId: "t", author: "fin", ops: [] } });
    for (const tag of ["history.undo", "history.redo"]) {
      expect(withoutClientVia(tag, { projectId: "p", txId: "u", stack: "owner" }), tag).toEqual({ projectId: "p", txId: "u" });
    }
    const merge = { projectId: "p", stack: "owner" };
    expect(withoutClientVia("history.merge", merge)).toBe(merge);
  });
});
