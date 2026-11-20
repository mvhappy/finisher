// The author the server stamps (D3, #339): one rule for the chain's stamp, `auth.whoami`'s
// `author` and a plugin command's tx (`chain/policy.ts` `stampedAuthor`).
import type { Principal } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { stampedAuthor, whoamiAuthor } from "../src/chain/policy.ts";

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
