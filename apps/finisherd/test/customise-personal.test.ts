// Personal keys (sub-project 9 Task 46, plan decision P6): a person's own device writes the keys
// the kernel table marks personal without `settings.admin`, and nobody else gains anything. Each
// call goes through the whole chain (`withChain`: resolution, authorization, the policy stage, the
// denial audit) to the handler as the server wires it (`customise/rpc.ts`), over real layer files
// (`support/customise-rig.ts`).

import { chmodSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type FinError, inlineValueBytes, type Principal, ruleOf, SCOPES } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { PolicyRule } from "../src/chain/policy.ts";
import type { Audit, AuditInput } from "../src/control/audit.ts";
import type { ControlStore } from "../src/control/db.ts";
import type { CustomiseRig } from "./support/customise-rig.ts";

// `settings-write.ts` reaches the native module through `config.ts`; nothing here calls into it.
// `kindNames` is read when `diagnostics.ts` loads.
vi.mock("@finisher/fin-node", () => ({ kindNames: () => [] }));

const { DeviceStore } = await import("../src/auth/devices.ts");
const { authorize } = await import("../src/chain/authorize.ts");
const { chainOf } = await import("../src/chain/chain.ts");
const { resolve } = await import("../src/chain/resolve.ts");
const { openControlStore } = await import("../src/control/db.ts");
const { serverCustomisePath } = await import("../src/customise/paths.ts");
const { PROJECT_CUSTOMISE_FILE } = await import("../src/customise/project-file.ts");
const { rpcHandlers } = await import("../src/customise/rpc.ts");
const { customiseHandlers } = await import("../src/customise/handlers.ts");
const { finError, finErrorRaw } = await import("../src/errors.ts");
const { chainHarness } = await import("./support/chain-harness.ts");
const { customiseRig, P, Q } = await import("./support/customise-rig.ts");

type SetArgs = { layer: "server" | "user" | "local" | "project" | "folder"; key: string; value: unknown; projectId?: string; challenge?: string };

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));

/** A person at the console (who holds `settings.admin`, as the chain asks of one) and an agent session: the direct handlers' callers. */
const person = { principal: { kind: "console", id: "c1", subject: "owner", human: true, scopes: ["settings.admin"], projects: "*" } as unknown as Principal, present: true };
const agent = { principal: { kind: "agent", id: "01eeeeeeeeeeeeeeeeeeeeeeee", scopes: [], projects: [P] } as unknown as Principal };

let rig: CustomiseRig;
beforeEach(() => {
  rig = customiseRig();
});
afterEach(() => rig.dispose());

describe("customise.set: personal keys", () => {
  /** Every scope there is but the one the rule waives. */
  const NO_ADMIN = SCOPES.filter((s) => s !== "settings.admin");
  const as = (kind: string, over: Record<string, unknown> = {}) => ({ kind, id: "x1", human: false, scopes: NO_ADMIN, projects: "*", branches: "*", ...over }) as unknown as Principal;
  const SESSION = { session: "01eeeeeeeeeeeeeeeeeeeeeeee" };
  const ARRANGEMENTS = { Edit: { zones: { left: [{ tabs: ["@finisher/ui-defaults:media", "@acme/brand:looks"], active: 0, size: 0.3 }] } } };
  const MAX = 32 * 1024;
  /** A document of exactly `bytes` bytes as the cap counts them: JSON indented by two spaces. */
  const sized = (bytes: number, fill = "x") => ({ pad: fill.repeat((bytes - JSON.stringify({ pad: "" }, null, 2).length) / Buffer.byteLength(fill)) });
  const settings = () => join(rig.sd, "settings.json");
  const userValues = () => (JSON.parse(readFileSync(settings(), "utf8")) as { customise?: { values?: Record<string, unknown> } }).customise?.values;

  let control: ControlStore;
  /** A paired device as the server mints it (`DeviceStore.principalOf`: the principal a proved device's connection carries). */
  let paired: Principal;
  beforeEach(() => {
    control = openControlStore(rig.sd, { serverId: "sid-1", checkpoint: false });
    paired = new DeviceStore(control, { append() {} } as unknown as Audit).principalOf({ id: "01dddddddddddddddddddddddd" });
  });
  afterEach(() => control.close());
  /** The minted device with its scopes narrowed: no device lacks `settings.admin` today, so the test makes one. */
  const device = (over: Partial<Principal> = {}): Principal => ({ ...paired, scopes: NO_ADMIN, ...over });

  /** That device as a row that names no person would make it: no subject. */
  const nobodys = (): Principal => {
    const { subject: _subject, ...rest } = device();
    return rest;
  };

  /** The project index the chain resolves against: both projects are indexed, neither is open. */
  const chainProjects = () => ({ isOpen: () => false, dirOf: () => undefined, indexedDirOf: (id: string) => (id === P || id === Q ? join(rig.projects, id) : undefined), resolveBranch: () => Effect.succeed("b"), branches: () => Effect.succeed([]), allowedRoots: () => Effect.succeed([rig.projects]) });

  /** The chain in front of the wired handler; client 1 is `who`. `origin`: its peer process is an agent session's. */
  function chained(who: Principal, over: { origin?: { session: string }; policies?: ReadonlyArray<PolicyRule> } = {}) {
    const c = chainHarness({ 1: who }, { projects: chainProjects(), ...(over.policies === undefined ? {} : { policies: over.policies }) }, ({ audit }) =>
      rpcHandlers({ customise: { sources: rig.sources, writer: rig.writer, log: (m: string) => void rig.logged.push(m) }, guard: (_t: string, e: unknown) => e, principalOf: (o: object) => chainOf(o)!.principal, audit } as never),
    );
    if (over.origin !== undefined) {
      const origin = over.origin;
      c.connections.get(1)!.peer = { pid: 4242 };
      c.connections.useLineage({ match: () => ({ ...origin, pid: 4242, start: null }) as never, lives: () => true });
    }
    const exit = (payload: SetArgs) => c.call(1, "customise.set", payload);
    return {
      audited: c.audited,
      /** A fresh confirmation code of the caller's connection, as its console shows one. */
      challenge: () => c.challenge(1),
      /** The answer of a call that went through. */
      set: async (payload: SetArgs) => Effect.runPromise(await exit(payload)),
      /** The refusal of a call that did not. */
      refused: async (payload: SetArgs) => Effect.runPromise(Effect.flip(await exit(payload))),
    };
  }
  const kinds = (c: { audited: ReadonlyArray<AuditInput> }) => c.audited.map((a) => a.kind);

  test("personal_key_is_written_by_a_persons_device_without_settings_admin", async () => {
    const c = chained(device());
    expect(await c.set({ layer: "user", key: "ui.arrangements", value: ARRANGEMENTS })).toEqual({ layer: "user", key: "ui.arrangements" });
    expect(userValues()).toEqual({ "ui.arrangements": ARRANGEMENTS });
  });

  describe("personal_key_is_never_project_settable_and_never_written_by_an_agent_or_plugin", () => {
    /** What each caller might ask for: the waived payload, and the two the waiver never covers. */
    const ASKS = [
      ["a personal key at the user layer", { layer: "user", key: "ui.locale", value: "de" }],
      ["a personal key at another layer", { layer: "server", key: "ui.locale", value: "de" }],
      ["a key that is not personal", { layer: "user", key: "ui.theme", value: "@acme/brand:night" }],
    ] as const;
    describe.each([
      ["an agent session", () => as("agent", { projects: [P] }), undefined, "HUMAN_ONLY"],
      ["an MCP client", () => as("mcp", { projects: [P] }), undefined, "HUMAN_ONLY"],
      ["a plugin", () => as("plugin"), undefined, "HUMAN_ONLY"],
      ["the local CLI, which an agent can run", () => as("local", { subject: "owner" }), undefined, "HUMAN_ONLY"],
      ["a device's key used from an agent's process", () => device(), SESSION, "HUMAN_ONLY"],
      ["a console, which is no device", () => as("console", { human: true, subject: "owner" }), undefined, "SCOPE_DENIED"],
      ["a device that is no person's", () => nobodys(), undefined, "SCOPE_DENIED"],
    ] as const)("%s, whatever else it holds", (_name, who, origin, code) => {
      test.each(ASKS)("is refused %s", async (_what, payload) => {
        const c = chained(who(), origin === undefined ? {} : { origin });
        const e = await c.refused(payload);
        expect(e.code).toBe(code);
        expect(existsSync(settings())).toBe(false);
        expect(kinds(c)).toEqual(["auth.denied"]);
      });
    });

    test("no project layer takes one, from a person with settings.admin either", async () => {
      const set = (a: SetArgs) => rig.direct["customise.set"](a, person);
      const project = await fail(set({ layer: "project", projectId: P, key: "ui.locale", value: "de" }));
      expect(project.code).toBe("CUSTOMISE_NOT_PROJECT_SETTABLE");
      for (const layer of ["local", "server"] as const) {
        const e = await fail(set({ layer, ...(layer === "local" ? { projectId: P } : {}), key: "ui.locale", value: "de" }));
        expect([e.code, e.details], layer).toEqual(["INVALID_REQUEST", { field: "layer", reason: "outsideScope", key: "ui.locale" }]);
      }
      expect(existsSync(join(rig.projects, P, PROJECT_CUSTOMISE_FILE))).toBe(false);
      expect(existsSync(serverCustomisePath(rig.sd))).toBe(false);
      expect(rig.audited).toEqual([]);
    });
  });

  test("non_personal_keys_keep_settings_admin", async () => {
    const c = chained(device());
    const e = await c.refused({ layer: "user", key: "ui.theme", value: "@acme/brand:night" });
    expect([e.code, (e.details as { scopes?: string[] }).scopes]).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
    expect(existsSync(settings())).toBe(false);
    expect(kinds(c)).toEqual(["auth.denied"]);
  });

  test("a_personal_key_outside_the_user_layer_keeps_settings_admin", async () => {
    const c = chained(device());
    for (const layer of ["server", "local", "project"] as const) {
      const e = await c.refused({ layer, ...(layer === "server" ? {} : { projectId: P }), key: "ui.locale", value: "de" });
      expect([e.code, (e.details as { scopes?: string[] }).scopes], layer).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
    }
  });

  test("a_device_that_holds_settings_admin_is_answered_as_it_was", async () => {
    // The waiver takes nothing from a holder of the scope: each ask gets the handler's own answer.
    const c = chained(paired);
    expect(await c.set({ layer: "user", key: "ui.locale", value: "de" })).toEqual({ layer: "user", key: "ui.locale" });
    const elsewhere = await c.refused({ layer: "server", key: "ui.locale", value: "de" });
    expect([elsewhere.code, elsewhere.details]).toEqual(["INVALID_REQUEST", { field: "layer", reason: "outsideScope", key: "ui.locale" }]);
    expect(await c.set({ layer: "user", key: "ui.theme", value: "@acme/brand:night" })).toEqual({ layer: "user", key: "ui.theme" });
    expect(userValues()).toEqual({ "ui.locale": "de", "ui.theme": "@acme/brand:night" });
  });

  test("a_console_writes_a_personal_key_as_any_other_with_its_scope_and_its_code", async () => {
    // No waiver for the console: it holds `settings.admin`, and the call is confirmed like every other write of it.
    const c = chained(as("console", { human: true, subject: "owner", scopes: SCOPES }));
    const payload = { layer: "user", key: "ui.locale", value: "de" } as const;
    const e = await c.refused(payload);
    expect([e.code, e.details]).toEqual(["CONFIRMATION_REQUIRED", { tag: "customise.set", reason: "missing", where: "console" }]);
    expect(existsSync(settings())).toBe(false);
    expect(await c.set({ ...payload, challenge: c.challenge() })).toEqual({ layer: "user", key: "ui.locale" });
    expect(userValues()).toEqual({ "ui.locale": "de" });
  });

  test("a_waived_call_still_meets_the_policy_stage", async () => {
    const asked: string[] = [];
    const policy: PolicyRule = (input) => {
      asked.push(`${input.tag} ${input.principal.kind}:${input.principal.id}`);
      return Effect.succeed({ deny: finError("RULE_DENIED", "a rule of this server forbids it", { rule: "test" }) });
    };
    const c = chained(device(), { policies: [policy] });
    const e = await c.refused({ layer: "user", key: "ui.locale", value: "de" });
    expect(e.code).toBe("RULE_DENIED");
    expect(asked).toEqual([`customise.set device:${paired.id}`]);
    expect(existsSync(settings())).toBe(false);
    // The chain's own denial row, as for any other refused call: who, the rule that refused, never the payload.
    expect(c.audited).toEqual([{ kind: "auth.denied", principal: { kind: "device", id: paired.id }, outcome: "denied", code: "RULE_DENIED", details: { rpc: "customise.set", transport: "socket", rule: "commandRules" } }]);
  });

  test("a_waived_call_still_meets_reach", async () => {
    // The waiver takes `settings.admin` off the list and nothing else: a project the device does not reach is still refused.
    const payload = { layer: "user", projectId: P, key: "ui.locale", value: "de" } as const;
    const c = chained(device({ projects: [Q] }));
    const e = await c.refused(payload);
    expect(e.code).toBe("PROJECT_NOT_FOUND");
    expect(c.audited.map((a) => [a.kind, (a.details as { rule?: string }).rule])).toEqual([["auth.denied", "reach"]]);
    // In reach, the same call gets as far as the handler, which refuses a project named for the `user` layer.
    const inReach = await chained(device({ projects: [P] })).refused(payload);
    expect([inReach.code, inReach.details]).toEqual(["INVALID_REQUEST", { field: "projectId", reason: "notForLayer" }]);
    expect(existsSync(settings())).toBe(false);
  });

  test("the_waiver_needs_an_origin_that_says_a_person_is_there", async () => {
    // The chain always passes the connection's origin. A caller of `authorize` that passes none
    // has not said a person is there, so the waiver does not apply and the scope is asked.
    const payload = { layer: "user", key: "ui.locale", value: "de" };
    const deps = chainProjects();
    const resolved = await run(resolve(ruleOf("customise.set"), payload, deps));
    const e = await fail(authorize("customise.set", device(), payload, resolved, deps));
    expect([e.code, (e.details as { scopes?: string[] }).scopes]).toEqual(["SCOPE_DENIED", ["settings.admin"]]);
  });

  test("oversize_value_is_refused_with_its_code", async () => {
    const c = chained(device());
    const e = await c.refused({ layer: "user", key: "ui.arrangements", value: sized(MAX + 1) });
    expect([e.code, e.details]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", { key: "ui.arrangements", max: MAX, size: MAX + 1 }]);
    expect(existsSync(settings())).toBe(false);
    expect(c.audited).toEqual([]);
  });

  test("the_cap_counts_bytes_not_characters", async () => {
    // Half the cap in characters, two bytes each.
    const value = { pad: "é".repeat(MAX / 2) };
    const text = JSON.stringify(value, null, 2);
    expect(text.length).toBeLessThan(MAX);
    const e = await chained(device()).refused({ layer: "user", key: "ui.arrangements", value });
    expect([e.code, (e.details as { size?: number }).size]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", Buffer.byteLength(text)]);
  });

  test("the_cap_counts_the_value_as_the_file_holds_it", async () => {
    // Under the cap as compact JSON, over it once indented: what it would take of the shared file.
    const value = { list: Array.from({ length: 6000 }, () => 1) };
    expect(Buffer.byteLength(JSON.stringify(value))).toBeLessThan(MAX);
    const e = await chained(device()).refused({ layer: "user", key: "ui.arrangements", value });
    expect([e.code, e.details]).toEqual(["CUSTOMISE_VALUE_TOO_LARGE", { key: "ui.arrangements", max: MAX, size: Buffer.byteLength(JSON.stringify(value, null, 2)) }]);
    expect(existsSync(settings())).toBe(false);
    // What a client measures before it sends is what the server counted: one function (`@finisher/contracts`).
    expect(inlineValueBytes(value)).toBe((e.details as { size: number }).size);
  });

  test("personal_key_holds_an_inline_value_within_the_size_cap", async () => {
    const c = chained(device());
    const value = sized(MAX);
    await c.set({ layer: "user", key: "ui.arrangements", value });
    expect(userValues()).toEqual({ "ui.arrangements": value });
    // It reads back whole, as it was sent: the server keeps the document and reads nothing into it.
    const got = await run(rig.direct["customise.get"]({ keys: ["ui.arrangements"] }, person));
    expect(got.values).toEqual([{ key: "ui.arrangements", valueJson: JSON.stringify(value), layer: "user", overrides: [] }]);
  });

  test("a_proto_key_in_a_document_is_stored_as_an_own_property_and_reaches_no_prototype", async () => {
    // As the wire delivers it: JSON's parser makes `__proto__` an own property, never the object's prototype.
    const value = JSON.parse(`{"__proto__": {"polluted": true}, "constructor": {"prototype": {"polluted": true}}, "Edit": {}}`) as Record<string, unknown>;
    await chained(device()).set({ layer: "user", key: "ui.arrangements", value });
    const stored = userValues()?.["ui.arrangements"] as Record<string, unknown>;
    expect(Object.keys(stored)).toEqual(["__proto__", "constructor", "Edit"]);
    expect(Object.getOwnPropertyDescriptor(stored, "__proto__")?.value).toEqual({ polluted: true });
    expect(({} as { polluted?: unknown }).polluted).toBeUndefined();
    // And it reads back with the key, as it was sent.
    const got = await run(rig.direct["customise.get"]({ keys: ["ui.arrangements"] }, person));
    expect(got.values.map((v) => v.valueJson)).toEqual([JSON.stringify(value)]);
  });

  test("locale_is_a_well_formed_tag_or_unset", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    expect(userValues()).toEqual({ "ui.locale": "pt-BR" });
    const e = await c.refused({ layer: "user", key: "ui.locale", value: "Portuguese (Brazil)" });
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "value", reason: "invalidValue", key: "ui.locale" }]);
    // Unset: the client follows the system.
    expect(await c.set({ layer: "user", key: "ui.locale", value: null })).toEqual({ layer: "user", key: "ui.locale", removed: true });
    expect(userValues() ?? {}).toEqual({});
  });

  test("locale_is_at_most_64_bytes", async () => {
    const c = chained(device());
    // 64 bytes, well formed: stored. Its bound is the tag's own length, not its JSON's.
    const longest = `en-x-${"aaaaaaaa-".repeat(6)}aaaaa`;
    expect(longest).toHaveLength(64);
    await c.set({ layer: "user", key: "ui.locale", value: longest });
    expect(userValues()).toEqual({ "ui.locale": longest });
    // One more, as well formed: refused as no language tag, and the stored one stays.
    const e = await c.refused({ layer: "user", key: "ui.locale", value: `${longest}a` });
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", { field: "value", reason: "invalidValue", key: "ui.locale" }]);
    expect(userValues()).toEqual({ "ui.locale": longest });
    // The security review's request: a well-formed tag of 36 KiB (3999 variants, each once).
    const huge = `en-${Array.from({ length: 3999 }, (_, i) => `abcde${String(i).padStart(3, "0")}`).join("-")}`;
    expect((await c.refused({ layer: "user", key: "ui.locale", value: huge })).details).toEqual({ field: "value", reason: "invalidValue", key: "ui.locale" });
  });

  test("a_managed_lock_is_told_to_a_caller_without_settings_admin", async () => {
    // One of the refusals such a caller is told whole: it needs it to stop asking, and it names no file's path.
    writeFileSync(join(rig.sd, "managed-settings.json"), JSON.stringify({ customise: { locks: { "ui.locale": "de" } } }));
    const e = await chained(device()).refused({ layer: "user", key: "ui.locale", value: "pt-BR" });
    expect([e.code, e.details]).toEqual(["CUSTOMISE_LOCKED", { key: "ui.locale", by: "managed" }]);
    expect(existsSync(settings())).toBe(false);
  });

  test("a_personal_write_is_audited_with_who_and_which_key_and_never_the_value", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    expect(c.audited).toEqual([{ kind: "customise.set", principal: { kind: "device", id: paired.id }, outcome: "ok", details: { rpc: "customise.set", layer: "user", key: "ui.locale" } }]);
  });

  test("a_personal_write_of_the_stored_value_writes_nothing_and_audits_nothing", async () => {
    const c = chained(device());
    const payload = { layer: "user", key: "ui.arrangements", value: ARRANGEMENTS } as const;
    const first = await c.set(payload);
    // A write replaces the file (temp, then rename), so the file's inode tells a write from none.
    const written = statSync(settings()).ino;
    expect(await c.set({ ...payload, value: structuredClone(ARRANGEMENTS) })).toEqual(first);
    expect(statSync(settings()).ino).toBe(written);
    expect(kinds(c)).toEqual(["customise.set"]);
  });

  test("removing_a_personal_key_that_is_not_set_writes_nothing_and_audits_nothing", async () => {
    const c = chained(device());
    expect(await c.set({ layer: "user", key: "ui.locale", value: null })).toEqual({ layer: "user", key: "ui.locale", removed: true });
    expect(existsSync(settings())).toBe(false);
    expect(c.audited).toEqual([]);
  });

  test("a_personal_document_with_its_keys_in_another_order_is_another_value", async () => {
    // The order of a document's keys is the client's to mean something by (its arrangements' order).
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.arrangements", value: { Edit: {}, Review: {} } });
    await c.set({ layer: "user", key: "ui.arrangements", value: { Review: {}, Edit: {} } });
    expect(Object.keys(userValues()?.["ui.arrangements"] as object)).toEqual(["Review", "Edit"]);
    expect(kinds(c)).toEqual(["customise.set", "customise.set"]);
  });

  test("a_repeated_write_of_another_key_is_still_written_and_audited", async () => {
    // Only a personal key's repeat is dropped: every other write is recorded as it was.
    const set = () => run(rig.direct["customise.set"]({ layer: "user", key: "ui.theme", value: "@acme/brand:night" }, person));
    await set();
    const written = statSync(settings()).ino;
    await set();
    expect(statSync(settings()).ino).not.toBe(written);
    expect(rig.audited.map((a) => a.kind)).toEqual(["customise.set", "customise.set"]);
  });

  describe("the settings file in the way of a personal write", () => {
    const payload = { layer: "user", key: "ui.arrangements", value: sized(MAX) } as const;
    /** Each way the shared file refuses a write, and what a caller without `settings.admin` is told of it. */
    const WAYS = [
      [
        "does not parse",
        // The parser's message quotes what it met.
        () => writeFileSync(settings(), `{"privacy": s3cret-in-the-file}`),
        ["SETTINGS_INVALID", "the server's settings file cannot be updated as it stands", { reason: "unreadable" }, "ask whoever administers this server to repair its settings file"],
      ],
      [
        "is full",
        () => writeFileSync(settings(), JSON.stringify({ fonts: { pad: "x".repeat(250 * 1024) } })),
        ["INVALID_REQUEST", "the server's settings file is full: the value does not fit", { field: "value", reason: "fileFull", section: "customise", max: 256 * 1024 }, "send a smaller value, or ask whoever administers this server to remove other settings"],
      ],
      [
        "fails as no code names",
        // A folder holds the name of the write's temporary file: Node's own error, which names it.
        () => mkdirSync(join(`${settings()}.${process.pid}.tmp`, "held"), { recursive: true }),
        ["INTERNAL", "customise.set failed inside the server", {}, "retry; if it fails again, ask whoever administers this server"],
      ],
    ] as const;

    test.each(WAYS)("a_caller_without_settings_admin_is_not_told_the_file_or_what_it_holds: it %s", async (_how, arrange, told) => {
      arrange();
      const e = await chained(device()).refused(payload);
      expect([e.code, e.message, e.details, e.fix]).toEqual(told);
      const said = JSON.stringify([e.message, e.details, e.fix]);
      expect(said).not.toContain(rig.sd);
      expect(said).not.toContain("s3cret");
    });

    test.each(WAYS)("a_holder_of_settings_admin_is_told_the_file_as_before: it %s", async (_how, arrange, told) => {
      arrange();
      const e = await chained(paired).refused(payload);
      expect(e.code).toBe(told[0]);
      expect(e.message).toContain(settings());
    });

    /** The refusal of the write while the server-data folder takes no new file (not on Windows, not as root). */
    const unwritable = async (who: Principal) => {
      chmodSync(rig.sd, 0o500);
      try {
        return await chained(who).refused(payload);
      } finally {
        chmodSync(rig.sd, 0o700);
      }
    };
    const CANNOT_CHMOD = process.platform === "win32" || process.getuid?.() === 0;

    test.skipIf(CANNOT_CHMOD)("a_caller_without_settings_admin_is_not_told_the_file_that_could_not_be_written", async () => {
      const e = await unwritable(device());
      expect([e.code, e.message, e.details, e.fix]).toEqual(["SETTINGS_WRITE_FAILED", "the server's settings file could not be written", { file: "settings.json" }, "retry; if it fails again, ask whoever administers this server"]);
    });

    test.skipIf(CANNOT_CHMOD)("a_holder_of_settings_admin_is_told_the_file_that_could_not_be_written", async () => {
      const e = await unwritable(paired);
      expect([e.code, e.details]).toEqual(["SETTINGS_WRITE_FAILED", { file: settings(), cause: "EACCES" }]);
    });

    describe("the_stored_value_sent_again_is_answered_as_any_other_value_when_the_file_cannot_take_a_write", () => {
      // Else a failing file would tell a caller that holds no read scope whether its guess is the stored value.
      const STORED = { Edit: { zones: "a" } };
      const OTHER = { Edit: { zones: "b" } };
      const said = (e: FinError) => [e.code, e.message, e.details, e.fix];
      /** The stored value sent again, then another of the same size: what each is answered, and whether the file was replaced. */
      const both = async (c: ReturnType<typeof chained>) => {
        const before = statSync(settings()).ino;
        const again = await c.refused({ layer: "user", key: "ui.arrangements", value: structuredClone(STORED) });
        const another = await c.refused({ layer: "user", key: "ui.arrangements", value: OTHER });
        return { again: said(again), another: said(another), replaced: statSync(settings()).ino !== before };
      };

      test("it is full", async () => {
        const c = chained(device());
        await c.set({ layer: "user", key: "ui.arrangements", value: STORED });
        // Other settings fill the file past what its readers read; the stored value is still in it.
        const held = JSON.parse(readFileSync(settings(), "utf8")) as Record<string, unknown>;
        writeFileSync(settings(), JSON.stringify({ ...held, fonts: { pad: "x".repeat(256 * 1024) } }, null, 2));
        const got = await both(c);
        expect(got.again).toEqual(["INVALID_REQUEST", "the server's settings file is full: the value does not fit", { field: "value", reason: "fileFull", section: "customise", max: 256 * 1024 }, "send a smaller value, or ask whoever administers this server to remove other settings"]);
        expect(got.another).toEqual(got.again);
        expect(got.replaced).toBe(false);
      });

      test.skipIf(CANNOT_CHMOD)("it cannot be written", async () => {
        const c = chained(device());
        await c.set({ layer: "user", key: "ui.arrangements", value: STORED });
        chmodSync(rig.sd, 0o500);
        try {
          const got = await both(c);
          expect(got.again).toEqual(["SETTINGS_WRITE_FAILED", "the server's settings file could not be written", { file: "settings.json" }, "retry; if it fails again, ask whoever administers this server"]);
          expect(got.another).toEqual(got.again);
          expect(got.replaced).toBe(false);
        } finally {
          chmodSync(rig.sd, 0o700);
        }
      });
    });

    test("what_is_withheld_from_the_caller_is_written_to_the_servers_log_and_never_the_value", async () => {
      // The owner diagnoses from the log what the caller was not told: the code, the key, who asked, and the refusal as it was made.
      writeFileSync(settings(), `{"privacy": s3cret-in-the-file}`);
      const c = chained(device());
      const e = await c.refused({ layer: "user", key: "ui.arrangements", value: { Edit: "v4lue-of-the-write" } });
      expect(e.message).toBe("the server's settings file cannot be updated as it stands");
      expect(rig.logged).toHaveLength(1);
      const line = rig.logged[0]!;
      expect(line.startsWith(`finisherd: customise.set: device ${paired.id} was not told why "ui.arrangements" was not set: SETTINGS_INVALID {"message":"${settings()} cannot be updated: it is not valid JSON`)).toBe(true);
      expect(line).not.toContain("v4lue-of-the-write");
      expect(line).not.toContain("\n");
      // A refusal the caller is told whole is not withheld, so it is not logged.
      await c.refused({ layer: "user", key: "ui.locale", value: "not a tag" });
      expect(rig.logged).toHaveLength(1);
    });

    /** What a caller without the scope is told of a failure nothing lists: that it failed, in fixed words. */
    const UNLISTED = ["INTERNAL", "customise.set failed inside the server", {}, "retry; if it fails again, ask whoever administers this server"];

    test("a_refusal_no_list_names_is_answered_without_its_words", async () => {
      // A refusal the file's writer does not make today, with a code of its own: it names the file and quotes it.
      rig.failSettingsWith(finErrorRaw("PATH_NOT_ALLOWED", `${settings()} is outside the allowed roots (s3cret-in-the-file)`, { path: settings() }, `move ${settings()}`));
      const e = await chained(device()).refused(payload);
      expect([e.code, e.message, e.details, e.fix]).toEqual(UNLISTED);
    });

    test("a_failure_before_the_caller_is_known_is_answered_without_its_words_too", async () => {
      // Not one of the steps that read or write the file, and thrown, not refused: the whole call is
      // covered, and until the principal is known nobody is taken for a holder of the scope.
      const h = customiseHandlers({
        guard: (_tag, self) => self,
        sources: rig.sources,
        writer: rig.writer,
        principalOf: () => {
          throw new Error(`${settings()}: s3cret-in-the-file`);
        },
        presentOf: () => true,
        audit: { append() {} },
        log() {},
      });
      const e = await fail(h["customise.set"](payload, {}));
      expect([e.code, e.message, e.details, e.fix]).toEqual(UNLISTED);
    });
  });

  test("a_personal_value_reads_back_to_a_person_and_never_to_an_agent", async () => {
    const c = chained(device());
    await c.set({ layer: "user", key: "ui.locale", value: "pt-BR" });
    const mine = await run(rig.direct["customise.get"]({ keys: ["ui.locale"] }, person));
    expect(mine.values).toEqual([{ key: "ui.locale", valueJson: '"pt-BR"', layer: "user", overrides: [] }]);
    expect((await run(rig.direct["customise.get"]({ projectId: P, keys: ["ui.locale"] }, agent))).values).toEqual([]);
  });
});
