// Arch D53 (#309): the named principal predicates and the rule predicates, over every kind.
import { readFileSync } from "node:fs";
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { PrincipalKind } from "./auth.ts";
import {
  actsForAgent,
  agentSessionIdOf,
  isAgentSession,
  isConsole,
  isCredential,
  isDevice,
  isLocalCli,
  isOwner,
  isPerson,
  isProved,
  isRevocable,
  OWNER_SUBJECT,
  RULE_WHO,
  type RuleWho,
  samePrincipal,
} from "./principal-is.ts";
import { SubjectIdSchema } from "./subject.ts";

const KINDS = PrincipalKind.literals;
const of = (kind: (typeof KINDS)[number], subject?: string) => ({ kind, id: `${kind}-1`, human: false, ...(subject === undefined ? {} : { subject }) });

/** Each kind-reading predicate and the kinds it holds for. */
const BY_KIND: Record<string, [(p: { readonly kind: string }) => boolean, ReadonlyArray<string>]> = {
  isProved: [isProved, ["local", "console", "device", "agent", "mcp", "plugin"]],
  isLocalCli: [isLocalCli, ["local"]],
  isConsole: [isConsole, ["console"]],
  isDevice: [isDevice, ["device"]],
  isAgentSession: [isAgentSession, ["agent"]],
  actsForAgent: [actsForAgent, ["agent", "mcp"]],
  isCredential: [isCredential, ["device", "agent", "mcp", "plugin"]],
  isRevocable: [isRevocable, ["device", "agent", "mcp"]],
};

describe("principal predicates", () => {
  test("every kind-reading predicate, over all seven kinds", () => {
    expect(KINDS).toHaveLength(7);
    for (const [name, [is, holds]] of Object.entries(BY_KIND)) {
      expect(KINDS.filter((k) => is(of(k))), name).toEqual(holds);
    }
  });

  test("a person and the owner are read from the subject alone, never from the kind", () => {
    for (const k of KINDS) {
      expect(isPerson(of(k)), k).toBe(false);
      expect(isOwner(of(k)), k).toBe(false);
      expect(isPerson(of(k, OWNER_SUBJECT)), k).toBe(true);
      expect(isOwner(of(k, OWNER_SUBJECT)), k).toBe(true);
      expect(isPerson(of(k, "u_1")), k).toBe(true);
      expect(isOwner(of(k, "u_1")), k).toBe(false);
    }
    expect(OWNER_SUBJECT).toBe("owner");
  });

  test("samePrincipal compares kind and id; agentSessionIdOf is an agent's id only", () => {
    for (const k of KINDS) {
      expect(samePrincipal(of(k), of(k)), k).toBe(true);
      expect(samePrincipal(of(k), { kind: k, id: "other" }), k).toBe(false);
      expect(agentSessionIdOf(of(k)), k).toBe(k === "agent" ? "agent-1" : undefined);
    }
    expect(samePrincipal({ kind: "agent", id: "x" }, { kind: "mcp", id: "x" })).toBe(false);
  });
});

describe("rule predicates", () => {
  /** The kinds of each `RuleWho`, in the order a refusal lists them. */
  const WANT: Record<RuleWho, ReadonlyArray<string>> = {
    sessionDrivers: ["local", "console", "device"],
    childDrivers: ["local", "console", "device", "agent"],
    sessionOwn: ["agent"],
    people: ["console", "device"],
    consoleOnly: ["console"],
    pairedDevices: ["device"],
  };

  test("each RuleWho's kinds, and its test over all seven kinds is membership in them", () => {
    expect(Object.keys(RULE_WHO).sort()).toEqual(Object.keys(WANT).sort());
    for (const who of Object.keys(WANT) as RuleWho[]) {
      expect(RULE_WHO[who].kinds, who).toEqual(WANT[who]);
      for (const k of KINDS) {
        expect(RULE_WHO[who].test(of(k)), `${who} × ${k}`).toBe(WANT[who].includes(k));
        // A subject does not change who a rule admits.
        expect(RULE_WHO[who].test(of(k, OWNER_SUBJECT)), `${who} × ${k} (owner)`).toBe(WANT[who].includes(k));
      }
    }
  });
});

describe("SubjectIdSchema", () => {
  const ok = Schema.is(SubjectIdSchema);
  // One list with fin-core's `subject_id_ok` (`crates/fin-core/tests/data/subject-ids.json`,
  // tested in `tx_fields.rs`, #645): a case added for one side holds for the other.
  const cases = JSON.parse(readFileSync(new URL("../../../crates/fin-core/tests/data/subject-ids.json", import.meta.url), "utf8")) as { ok: string[]; bad: string[] };
  test("a plain path part of 1–64 characters, as fin-core's subject_id_ok", () => {
    expect(cases.ok.length > 0 && cases.bad.length > 0).toBe(true);
    for (const s of cases.ok) expect(ok(s), JSON.stringify(s)).toBe(true);
    for (const s of cases.bad) expect(ok(s), JSON.stringify(s)).toBe(false);
  });
});
