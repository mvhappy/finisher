// The person's record of critics (8J Task 5; plugins-first-class §3.2): `review.policy`'s
// `autoMerge.roles` are qualified role ids and `autoMerge.critics: [{id, sha256}]` names the
// critics the `auto` merge gate accepts, each a loaded role that declares `critic: true`, pinned
// by the hash it has now. The policy and audit schemas take qualified ids; reviews 0005 maps the
// bare names an older policy holds to the bundled pack's ids.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { auditDetailsValid, type FinError, ReviewPolicyPayload } from "@finisher/contracts";
import { Effect, Exit, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { CONSOLE } from "../src/principal.ts";
import { policyHandler } from "../src/reviews/policy.ts";
import { makeReviews } from "../src/reviews/service.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { chainHarness, codeOf, errorOf } from "./support/chain-harness.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const projects: ChainProjects = {
  isOpen: () => true,
  dirOf: () => "/p",
  resolveBranch: (_p, ref) => (ref === "main" ? Effect.succeed("main") : Effect.fail({ code: "BRANCH_NOT_FOUND", message: ref, details: {} } as unknown as FinError)),
  branches: () => Effect.succeed([{ id: "main", author: "user" }]),
};

let dir: string;
const stores: ControlStore[] = [];
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "policy-critics-"));
});
afterEach(async () => {
  await Promise.all(stores.splice(0).map((s) => s.close()));
  rmSync(dir, { recursive: true, force: true });
});
const control = (chains?: ChainRegistry): ControlStore => {
  const s = openControlStore(dir, { serverId: "sid-1", checkpoint: false, ...(chains === undefined ? {} : { chains }) });
  stores.push(s);
  return s;
};

const critic = BUNDLED_ROLES.get("critic")!;
const editor = BUNDLED_ROLES.get("editor")!;

function setup() {
  const reviews = makeReviews(control());
  const h = chainHarness({ 1: CONSOLE }, { projects, reviews: reviews.chain, gate: reviews.gate }, ({ audit }) => ({
    "review.policy": policyHandler({ reviews, projects, audit, transport: "socket", autoMergeAvailable: true, roles: () => [...BUNDLED_ROLES.values()] }),
  }));
  const set = (autoMerge: Record<string, unknown>) => h.call(1, "review.policy", { projectId: A, autoMerge, challenge: h.challenge(1) });
  return { h, reviews, set };
}

describe("review.policy records critics", () => {
  test("a flagged loaded role is recorded by id and hash, stored, answered and audited", async () => {
    const { h, reviews, set } = setup();
    const entry = { id: critic.id, sha256: critic.sha256 };
    const exit = await set({ enabled: true, roles: [editor.id], critics: [entry, entry] });
    expect(Exit.isSuccess(exit) && (exit.value as { policy: { autoMerge: unknown } }).policy.autoMerge).toEqual({ enabled: true, roles: [editor.id], critics: [entry] });
    expect(reviews.store.policy(A).autoMerge).toEqual({ enabled: true, roles: [editor.id], critics: [entry] });
    const row = h.audited.find((e) => e.kind === "review.policy")!;
    expect((row.details as { new: unknown }).new).toMatchObject({ autoMerge: true, autoMergeRoles: [editor.id], autoMergeCritics: [entry] });
    expect(auditDetailsValid("review.policy", row.details ?? {})).toBe(true);
  });

  test("recording_unflagged_role_refused: a role without critic: true, an unknown role or another hash changes nothing", async () => {
    const { h, reviews, set } = setup();
    expect(errorOf(await set({ enabled: true, critics: [{ id: editor.id, sha256: editor.sha256 }] }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "critics", role: editor.id, reason: "notCritic" } });
    expect(errorOf(await set({ enabled: true, critics: [{ id: "@someone/pack:critic", sha256: critic.sha256 }] }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "critics", reason: "unknown" } });
    expect(errorOf(await set({ enabled: true, critics: [{ id: critic.id, sha256: "0".repeat(64) }] }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "critics", reason: "criticChanged" } });
    expect(reviews.store.policy(A).autoMerge).toEqual({ enabled: false });
    expect(h.audited.filter((e) => e.kind === "review.policy")).toEqual([]);
  });

  test("roles are qualified ids: a bare name is refused with the id to use", async () => {
    const { set } = setup();
    expect(errorOf(await set({ enabled: true, roles: ["editor"] }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "roles", role: "editor" }, fix: expect.stringContaining(editor.id) });
    expect(codeOf(await set({ enabled: true, roles: [editor.id] }))).toBeUndefined();
  });

  test("qualified_role_id_accepted_by_policy_and_audit (RoleNameSchema, RoleWord)", () => {
    const decodes = Schema.is(ReviewPolicyPayload);
    for (const id of ["@finisher/agents:critic", "@a-b/c-d:clip-finder", "editor"]) expect(decodes({ projectId: A, autoMerge: { enabled: true, roles: [id], critics: [{ id, sha256: "a".repeat(64) }] } }), id).toBe(true);
    for (const id of ["@finisher/agents:Critic", "@finisher:critic", "finisher/agents:critic", "Not A Role"]) expect(decodes({ projectId: A, autoMerge: { enabled: true, roles: [id] } }), id).toBe(false);
    expect(decodes({ projectId: A, autoMerge: { enabled: true, critics: [{ id: critic.id, sha256: "xyz" }] } })).toBe(false);
    const word = (autoMergeRoles: string[]) => ({ projectId: A, transport: "socket", old: { protected: [], requireReview: false, autoMerge: false }, new: { protected: [], requireReview: false, autoMerge: true, autoMergeRoles, autoMergeCritics: [{ id: critic.id, sha256: critic.sha256 }] } });
    expect(auditDetailsValid("review.policy", word(["@finisher/agents:editor", "editor"]))).toBe(true);
    expect(auditDetailsValid("review.policy", word(["@Finisher/agents:editor"]))).toBe(false);
  });
});

describe("reviews 0005", () => {
  test("autoMerge_roles_migrated_to_qualified: bare names become the bundled pack's ids; a qualified one is kept", async () => {
    const reviews = CONTROL_CHAINS.get("reviews")!;
    const core = CONTROL_CHAINS.get("core")!;
    const format4 = new ChainRegistry();
    format4.register("core", core.migrations, core);
    format4.register("reviews", reviews.migrations.slice(0, 4), { formatVersion: 4, minReaderVersion: 3 });
    const old = control(format4);
    const put = old.db.prepare("INSERT INTO branch_policy (projectId, protected, requireReview, autoMerge) VALUES (?, '[\"main\"]', 0, ?)");
    put.run(A, JSON.stringify({ enabled: true, roles: ["editor", "@someone/pack:fixer"], enabledBy: "console:console" }));
    put.run("01bbbbbbbbbbbbbbbbbbbbbbbb", JSON.stringify({ enabled: false }));
    await old.close();
    stores.pop();
    const store = new ReviewStore(control());
    expect(store.policy(A).autoMerge).toEqual({ enabled: true, roles: ["@finisher/agents:editor", "@someone/pack:fixer"] });
    expect(store.autoMergeEnabledBy(A)).toBe("console:console");
    expect(store.policy("01bbbbbbbbbbbbbbbbbbbbbbbb").autoMerge).toEqual({ enabled: false });
  });

  test("a format-4 reader refuses a migrated database: minReaderVersion is 5", async () => {
    const reviews = CONTROL_CHAINS.get("reviews")!;
    const core = CONTROL_CHAINS.get("core")!;
    expect(reviews).toMatchObject({ formatVersion: 5, minReaderVersion: 5 });
    await control().close();
    stores.pop();
    // A format-4 reader ignores `critics` and, with `roles` absent, would accept any role named critic.
    const format4 = new ChainRegistry();
    format4.register("core", core.migrations, core);
    format4.register("reviews", reviews.migrations.slice(0, 4), { formatVersion: 4, minReaderVersion: 3 });
    let err: unknown;
    try {
      control(format4);
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "reviews", minReaderVersion: 5, readerVersion: 4 }] } });
  });
});
