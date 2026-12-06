import { expect, test } from "vitest";
import { defaultScopes, type Principal, PrincipalKind, PrincipalSchema } from "./auth.ts";
import { Schema } from "effect";
import { RPCS as DEVICE_RPCS } from "./rpc/device.ts";
import { STREAM_RPCS } from "./stream-rpcs.ts";
import { RPCS as REVIEW_RPCS } from "./rpc/review.ts";
import { FinRpcs } from "./rpc.ts";
import { RULE_WHO } from "./principal-is.ts";
import { mayCall, needsConfirmation, requiredScopes, ruleOf, TARGET_RPCS, WRITE_RPCS } from "./scope-checks.ts";
import { HUMAN_ONLY, RPC_SCOPES, type ResolverName, type RpcRule, SCOPES } from "./scopes.ts";
import { isDryRunCommit } from "./tx-commit.ts";

/** The rules that opt out of the typed confirmation, and why. */
const OPTED_OUT: Record<string, "readOnly" | "service"> = {
  "console.challenge": "readOnly",
  "diagnostics.export": "readOnly",
  "auth.audit.list": "readOnly",
  "auth.credential.list": "readOnly",
  "server.stop": "service",
  "agent.key.list": "readOnly",
  "agent.local.show": "readOnly",
  "agent.local.test": "readOnly",
  "agent.hooks.list": "readOnly",
  "auth.pair.pending": "readOnly",
  "auth.device.list": "readOnly",
  "auth.devices.watch": "readOnly",
};

/** The resolver a payload field needs (spec §4.4 stage 3). */
const NEEDS: Record<string, ResolverName> = {
  projectId: "project",
  pinned: "project",
  branch: "branch",
  from: "branch",
  into: "branch",
  tx: "branch",
  path: "probePath",
  importDir: "importDir",
  out: "outDir",
  project: "jobProject",
  job: "job",
  itemId: "review",
};

test("rpc_scopes_cover_every_rpc", () => {
  const tags = [...FinRpcs.requests.keys()].sort();
  expect(Object.keys(RPC_SCOPES).sort()).toEqual(tags);
  for (const tag of tags) {
    const rule = ruleOf(tag as keyof typeof RPC_SCOPES);
    expect(rule.scopes.length, tag).toBeGreaterThan(0);
    for (const s of rule.scopes) expect(SCOPES, tag).toContain(s);
    const rpc = FinRpcs.requests.get(tag) as unknown as { payloadSchema: { fields?: Record<string, unknown> } };
    const fields = Object.keys(rpc.payloadSchema.fields ?? {});
    for (const f of fields) {
      // An export's `out` is a file, maybe relative to the project's folder (6E Task 14); a file command's is a folder, checked alike (8L Task 7).
      // `project.open`'s `projectId` is its folder by id (`openDir`, #318).
      const need = f === "dir" || (f === "projectId" && tag === "project.open") ? (tag === "project.create" ? "createDir" : "openDir") : f === "out" && (tag === "media.render" || tag === "plugin.file.run") ? "outFile" : NEEDS[f];
      // `library.file`'s `path` and `library.files`' `dir` are relative to a library root, not a filesystem path to resolve;
      // `settings.write`'s `path` names a settings section (5B Decision 27).
      const notAFile = (tag.startsWith("library.") && (f === "path" || f === "dir")) || (tag === "settings.write" && f === "path");
      // `plugin.enable`'s `projectId` names the crash loop to end (8J Task 1), not a project to serve
      // or reopen: the owner's call, and the handler refuses an id this server does not know.
      const notServed = tag === "plugin.enable" && f === "projectId";
      // A read that never reopens checks a `projectId`'s reach with `projectReach` (8I Task 10 review).
      const resolvers = rule.resolve ?? [];
      const met = need === "project" && resolvers.includes("projectReach") ? "projectReach" : need;
      if (need !== undefined && !notAFile && !notServed) expect(resolvers, `${tag}.${f}`).toContain(met);
    }
    // Every write target is a payload field the branch resolver covers.
    // (A review item's `target` is added by the `review` resolver, not sent.)
    for (const w of [...(rule.writes ?? []), ...(rule.targets ?? [])]) {
      if (w === "target" && (rule.resolve ?? []).includes("review")) continue;
      expect(fields, tag).toContain(w.split(".")[0]);
    }
    if (rule.author !== undefined) expect(fields, tag).toContain(rule.author);
  }
  // A library's root is a device's path to check (5B Decision 32).
  expect(ruleOf("library.add").resolve).toContain("libraryRoot");
  expect(ruleOf("registry.add").resolve).toContain("registryPaths");
  // Only the handshake is public.
  expect(tags.filter((t) => RPC_SCOPES[t as keyof typeof RPC_SCOPES].scopes.includes("public"))).toEqual(["auth.prove", "server.hello"]);
});

test("escalations_add_the_human_only_scopes", () => {
  expect(requiredScopes("project.takeover", { projectId: "p", confirm: false })).toEqual(["project.admin"]);
  expect(requiredScopes("project.takeover", { projectId: "p", confirm: true })).toEqual(["project.admin", "project.confirm"]);
  expect(requiredScopes("project.open", { dir: "/d" }, { attached: true })).toEqual(["project.read"]);
  expect(requiredScopes("project.open", { dir: "/d" }, { attached: false })).toEqual(["project.read", "project.write"]);
  expect(requiredScopes("project.open", { dir: "/d", relocate: true }, { attached: true })).toEqual(["project.read", "project.confirm"]);
});

test("media_previewFrames_needs_jobs_submit_like_look_and_thumbs (#24)", () => {
  const p = { projectId: "p", at: ["0"] };
  expect(requiredScopes("media.previewFrames", p)).toEqual(["project.read", "jobs.submit"]);
  expect(requiredScopes("media.previewFrames", p)).toEqual(requiredScopes("media.thumbs", p));
});

test("media_look_needs_project_write_only_to_name_a_folder (6A Tasks 11-12 review M1)", () => {
  expect(requiredScopes("media.look", { projectId: "p", at: ["0"] })).toEqual(["project.read", "jobs.submit"]);
  expect(requiredScopes("media.look", { projectId: "p", at: ["0"], out: "/d" })).toEqual(["project.read", "jobs.submit", "project.write"]);
  expect(requiredScopes("media.capabilities", {})).toEqual(["server.read"]);
  // 6B-1 Task 13: reading the cache's state is the server's; evicting is the owner's (human-only).
  expect(requiredScopes("media.cache.status", {})).toEqual(["server.read"]);
  expect(requiredScopes("media.cache.gc", {})).toEqual(["settings.admin"]);
  expect(requiredScopes("media.cache.gc", { toGiB: 1 })).toEqual(["settings.admin"]);
  // 6B-1 Task 17: a capability URL takes `project.read` (reach over the entry's projects is the handler's).
  expect(requiredScopes("media.url", { key: "k", file: "proxy.mp4" })).toEqual(["project.read"]);
  // 6F Decision 17: the asset form, its project resolved for reach.
  expect(requiredScopes("media.url", { projectId: "01jp", asset: "as1", branch: "main" })).toEqual(["project.read"]);
  // 6F Task 5 (Decision 18): a pinned font file's URL, its project resolved for reach.
  expect(requiredScopes("fonts.url", { projectId: "01jp", sha256: "a".repeat(64) })).toEqual(["project.read"]);
});

test("diagnostics_admin_guards_consent_purge_project_default_and_content (5A Task 7)", () => {
  expect(requiredScopes("diagnostics.consent", { purpose: "diagnostics", value: "off" })).toEqual(["diagnostics.admin"]);
  expect(requiredScopes("diagnostics.purge", { selector: "all" })).toEqual(["diagnostics.admin"]);
  expect(requiredScopes("diagnostics.project", { projectId: "p", collect: "never" })).toEqual(["diagnostics.read"]);
  expect(requiredScopes("diagnostics.project", { projectId: "p", collect: "default" })).toEqual(["diagnostics.read", "diagnostics.admin"]);
  expect(requiredScopes("diagnostics.export", {})).toEqual(["diagnostics.read"]);
  expect(requiredScopes("diagnostics.export", { content: true })).toEqual(["diagnostics.read", "diagnostics.admin"]);
  // Training on is a device's alone; nothing else is device-only.
  const deviceOnly = (tag: keyof typeof RPC_SCOPES, p: unknown) => ruleOf(tag).deviceOnly?.(p as never) === true;
  expect(deviceOnly("diagnostics.consent", { purpose: "training", value: "on" })).toBe(true);
  expect(deviceOnly("diagnostics.consent", { purpose: "training", value: "off" })).toBe(false);
  expect(deviceOnly("diagnostics.consent", { purpose: "diagnostics", value: "on" })).toBe(false);
  expect(Object.keys(RPC_SCOPES).filter((t) => ruleOf(t as keyof typeof RPC_SCOPES).deviceOnly !== undefined)).toEqual(["diagnostics.consent"]);
});

test("customise.set is the only rule that waives its own scopes for a personal payload (sub-project 9 P6)", () => {
  // A second rule that gained `personal` would have its scopes waived for every person's own device.
  expect(Object.keys(RPC_SCOPES).filter((t) => ruleOf(t as keyof typeof RPC_SCOPES).personal !== undefined)).toEqual(["customise.set"]);
});

/** The payloads that escalate to a human-only scope (each rule's escalations, by hand). */
const ESCALATING: Array<[keyof typeof RPC_SCOPES, unknown]> = [
  ["project.open", { dir: "/d", relocate: true }],
  ["project.takeover", { projectId: "p", confirm: true }],
  ["diagnostics.project", { projectId: "p", collect: "default" }],
  ["diagnostics.export", { content: true }],
  ["plugin.plan", { id: "@a/b", allowDowngrade: true }],
];

test("confirmation_is_on_by_default_for_human_only_calls (Decision 30, review of Task 7 L2)", () => {
  const tags = Object.keys(RPC_SCOPES) as Array<keyof typeof RPC_SCOPES>;
  const human = (t: keyof typeof RPC_SCOPES, p: unknown = {}) => requiredScopes(t, p).some((s) => HUMAN_ONLY.has(s));
  const needsHuman = tags.filter((t) => human(t) || ESCALATING.some(([e, p]) => e === t && human(t, p)));
  const optedOut = needsHuman.filter((t) => ruleOf(t).unconfirmed !== undefined);
  const confirmed = needsHuman.filter((t) => ruleOf(t).unconfirmed === undefined);
  // The opt-outs change nothing (or are the service stop): each is named here on purpose.
  expect(Object.fromEntries(optedOut.map((t) => [t, ruleOf(t).unconfirmed]))).toEqual(OPTED_OUT);
  // Every other human-only call takes the challenge code, and asks for it through the rule.
  for (const tag of confirmed) {
    const rpc = FinRpcs.requests.get(tag) as unknown as { payloadSchema: { fields?: Record<string, unknown> } };
    expect(Object.keys(rpc.payloadSchema.fields ?? {}), tag).toContain("challenge");
    const payload = ESCALATING.find(([e]) => e === tag)?.[1] ?? {};
    expect(needsConfirmation(tag, payload), tag).toBe(true);
  }
  expect(confirmed.length).toBeGreaterThan(0);
  // A call that needs no human-only scope never needs a code.
  expect(needsConfirmation("project.takeover", { projectId: "p", confirm: false })).toBe(false);
  expect(needsConfirmation("diagnostics.export", { content: true })).toBe(false);
});

test("defaults_follow_owner_decision_5", () => {
  for (const s of HUMAN_ONLY) expect(SCOPES).toContain(s);
  const local = defaultScopes("local");
  for (const s of HUMAN_ONLY) expect(local).not.toContain(s);
  expect(local).toContain("branch.protected");
  expect(local).toContain("review.decide");
  expect(defaultScopes("console")).toEqual(SCOPES);
  expect(defaultScopes("anonymous")).toEqual(["public"]);
  expect(defaultScopes("agent")).toEqual([]);
});

test("job_rpcs_need_jobs_scopes_by_ownership (5C-2 Decision 5)", () => {
  expect(requiredScopes("jobs.submit", { kind: "k", params: {} })).toEqual(["jobs.submit"]);
  expect(requiredScopes("jobs.submit", { kind: "k", params: {} }, { kindScopes: ["library.scan"] })).toEqual(["jobs.submit", "library.scan"]);
  for (const t of ["jobs.get", "jobs.list", "jobs.wait", "jobs.watch"] as const) expect(requiredScopes(t, {}), t).toEqual(["jobs.read"]);
  for (const t of ["jobs.cancel", "jobs.pause", "jobs.resume"] as const) {
    expect(requiredScopes(t, { job: "j" }, { job: "own" }), t).toEqual(["jobs.read", "jobs.submit"]);
    // An unknown or invisible job costs what one's own does: the answer leaks nothing.
    expect(requiredScopes(t, { job: "j" }, { job: "none" }), t).toEqual(["jobs.read", "jobs.submit"]);
    expect(requiredScopes(t, { job: "j" }, { job: "other" }), t).toEqual(["jobs.read", "jobs.control"]);
  }
  for (const t of ["jobs.pause", "jobs.resume"] as const) expect(requiredScopes(t, { all: true }), t).toEqual(["jobs.read", "jobs.control"]);
  expect(requiredScopes("jobs.workers", {})).toEqual(["jobs.control"]);
  // Review M2: `{all}` and `jobs.workers` act on every project, and are the only rules that do.
  const all = (Object.keys(RPC_SCOPES) as Array<keyof typeof RPC_SCOPES>).filter((t) => ruleOf(t).allProjects !== undefined).sort();
  // `project.create` without a folder (#318): placed in the server's project folder, no project of the caller's.
  // `analysis.status` without a project (8C Task 17): the whole analysis cache's totals.
  expect(all).toEqual(["analysis.status", "jobs.pause", "jobs.resume", "jobs.workers", "project.create"]);
  expect(ruleOf("analysis.status").allProjects?.({} as never)).toBe(true);
  expect(ruleOf("analysis.status").allProjects?.({ projectId: "p" } as never)).toBe(false);
  expect(ruleOf("project.create").allProjects?.({ name: "n", rate: "30" } as never)).toBe(true);
  expect(ruleOf("project.create").allProjects?.({ dir: "/p", name: "n", rate: "30" } as never)).toBe(false);
  for (const t of ["jobs.pause", "jobs.resume"] as const) {
    expect(ruleOf(t).allProjects?.({ all: true } as never), t).toBe(true);
    expect(ruleOf(t).allProjects?.({ job: "j" } as never), t).toBe(false);
  }
  expect(ruleOf("jobs.workers").allProjects?.({} as never)).toBe(true);
  // No job scope is human-only; a kind's human-only scope is confirmed by default.
  for (const s of ["jobs.read", "jobs.submit", "jobs.control"] as const) expect(HUMAN_ONLY.has(s)).toBe(false);
  expect(needsConfirmation("jobs.submit", { kind: "k", params: {} })).toBe(false);
  expect(needsConfirmation("jobs.submit", { kind: "k", params: {} }, { kindScopes: ["library.admin"] })).toBe(true);
  for (const t of ["jobs.submit", "jobs.cancel", "jobs.pause", "jobs.resume"] as const) expect(WRITE_RPCS.has(t), t).toBe(false);
});

test("writes_required_on_writing_rules: exactly the RPCs whose handlers write through the guard", () => {
  // The handlers that pass a write guard to the store (`meta(options)` in finisherd's handlers).
  expect([...WRITE_RPCS].sort()).toEqual(
    [
      "asset.reprobe",
      "branch.create",
      "branch.set",
      "history.checkpoint",
      "history.cherryPick",
      "history.drop",
      "history.merge",
      "history.redo",
      "history.revert",
      "history.undo",
      "media.matte.encode",
      "media.refresh",
      "project.recover",
      "review.close",
      "review.decide",
      "review.merge",
      "tx.commit",
    ].sort(),
  );
  // A new branch's author is stamped by the server for branch-limited principals.
  expect(ruleOf("branch.create").author).toBe("author");
  expect(ruleOf("project.recover").author).toBe("author");
});

test("limits_only_rules_write_nothing (U2 stage 3 Task 12)", () => {
  // `limitsOnly` skips protection and the policy gate: only a call that writes no records may say so.
  const flagged = Object.entries(RPC_SCOPES).filter(([, r]) => (r as RpcRule).limitsOnly === true);
  expect(flagged.map(([t]) => t)).toEqual(["project.takeover"]);
  for (const [tag, r] of flagged) {
    expect((r as RpcRule).writes, tag).toBeUndefined();
    expect(WRITE_RPCS.has(tag as never), tag).toBe(false);
  }
});

test("targets_name_the_branch_of_the_calls_that_act_on_one_without_a_record", () => {
  // Arch D40 review N1: the server's own commit of a hash or a relink still acts on the
  // caller's branch, so the policy stage checks it as `project.acknowledgeRewind`'s.
  // A presence drag (arch D50, #321) names its branch inside the state: `state.drag.branch`.
  // A lease takeover (U2 stage 3 Task 12) acts on its `branch`, `main` when absent (`branchDefault`).
  expect([...TARGET_RPCS].sort()).toEqual(["asset.hash", "asset.relink", "presence.update", "project.acknowledgeRewind", "project.takeover"]);
  expect(ruleOf("presence.update").targets).toEqual(["state.drag.branch"]);
  for (const t of [...TARGET_RPCS].filter((t) => t !== "presence.update")) {
    expect(ruleOf(t).targets, t).toEqual(["branch"]);
    expect(WRITE_RPCS.has(t), t).toBe(false);
  }
});

test("reopening_a_closed_project_needs_project_write", () => {
  expect(requiredScopes("project.status", { projectId: "p" }, { reopens: false })).toEqual(["project.read"]);
  expect(requiredScopes("project.status", { projectId: "p" }, { reopens: true })).toEqual(["project.read", "project.write"]);
  expect(requiredScopes("tx.commit", { projectId: "p" }, { reopens: true })).toEqual(["project.read", "project.write"]);
});

test("tx_commit_dry_run_needs_only_project_read (spec 4 §4.9.7 question 10)", () => {
  expect(isDryRunCommit({ projectId: "p", dryRun: true })).toBe(true);
  for (const p of [{ projectId: "p" }, { projectId: "p", dryRun: false }, { dryRun: "true" }, null, undefined]) expect(isDryRunCommit(p), JSON.stringify(p)).toBe(false);
  expect(requiredScopes("tx.commit", { projectId: "p", dryRun: true })).toEqual(["project.read"]);
  expect(requiredScopes("tx.commit", { projectId: "p" })).toEqual(["project.read", "project.write"]);
  expect(requiredScopes("tx.commit", { projectId: "p", dryRun: false })).toEqual(["project.read", "project.write"]);
  // Still a write for the policy stage: the branch guard goes to the store, which checks it.
  expect(WRITE_RPCS.has("tx.commit")).toBe(true);
  expect(ruleOf("tx.commit").writes).toEqual(["tx.branch"]);
});

test("human_only_needs_follow_the_payload_alone (never whether a project is open)", () => {
  const facts = [{}, { attached: true }, { attached: false }, { reopens: true }, { attached: true, reopens: true }];
  const payloads: Array<[keyof typeof RPC_SCOPES, unknown]> = [
    ["project.open", { dir: "/d" }],
    ["project.open", { dir: "/d", relocate: true }],
    ["project.takeover", { projectId: "p", confirm: true }],
    ["project.takeover", { projectId: "p", confirm: false }],
    ["diagnostics.project", { projectId: "p", collect: "default" }],
    ["diagnostics.project", { projectId: "p", collect: "never" }],
  ];
  for (const [tag, payload] of payloads) {
    const human = facts.map((f) => requiredScopes(tag, payload, f).filter((s) => HUMAN_ONLY.has(s)).join(","));
    expect(new Set(human).size, `${tag} ${JSON.stringify(payload)}`).toBe(1);
  }
});

// 5B Task 1 (Decision 1): the pairing, device, environment and settings RPCs.
const DEVICE_TAGS = DEVICE_RPCS.map((r) => r._tag);

test("device_rpcs_have_rules", () => {
  expect(DEVICE_TAGS.length).toBe(14);
  for (const tag of DEVICE_TAGS) {
    expect(FinRpcs.requests.has(tag), tag).toBe(true);
    expect(ruleOf(tag).scopes.length, tag).toBeGreaterThan(0);
  }
});

test("device_default_scopes_are_all", () => {
  expect(defaultScopes("device")).toEqual(SCOPES);
});

test("device_rules_human_only: every write needs auth.admin or settings.admin; only reads opt out", () => {
  const reads = new Set(["env.describe", "auth.pair.pending", "auth.device.list", "auth.devices.watch"]);
  for (const tag of DEVICE_TAGS) {
    const rule = ruleOf(tag);
    if (tag === "env.describe") {
      expect(rule.scopes).toEqual(["server.read"]);
      continue;
    }
    expect(rule.scopes, tag).toEqual([tag === "settings.write" ? "settings.admin" : "auth.admin"]);
    expect(rule.scopes.every((s) => HUMAN_ONLY.has(s)), tag).toBe(true);
    if (reads.has(tag)) expect(rule.unconfirmed, tag).toBe("readOnly");
    else {
      expect(rule.unconfirmed, tag).toBeUndefined();
      expect(needsConfirmation(tag, {}), tag).toBe(true);
    }
  }
  // The `self` offer's opt-out depends on its payload (Decision 21).
  const offer = ruleOf("auth.pair.offer").unconfirmedIf as (p: unknown) => string | undefined;
  expect(offer({ self: true })).toBe("service");
  expect(offer({})).toBeUndefined();
  expect(offer({ self: false })).toBeUndefined();
});

test("device_confirmed_rules_take_a_code (5B Task 4: the payload keeps `challenge`)", () => {
  const device = { kind: "device" as const, human: true };
  const confirmed = (Object.keys(RPC_SCOPES) as Array<keyof typeof RPC_SCOPES>).filter((t) => needsConfirmation(t, {}, {}, device));
  expect(confirmed).toEqual(["server.stop"]);
  for (const tag of confirmed) {
    const rpc = FinRpcs.requests.get(tag) as unknown as { payloadSchema: { fields?: Record<string, unknown> } };
    expect(Object.keys(rpc.payloadSchema.fields ?? {}), tag).toContain("challenge");
  }
});

test("review_rpcs_have_rules (5E Decision 23, spec §8.6)", () => {
  // Opening, commenting and refreshing are `review.write`; reading is `project.read`.
  for (const t of ["review.request", "review.comment", "review.refresh"] as const) expect(requiredScopes(t, {}), t).toEqual(["review.write"]);
  for (const t of ["review.list", "review.get", "review.watch", "review.policy.get"] as const) expect(requiredScopes(t, {}), t).toEqual(["project.read"]);
  // Deciding, merging and closing are `review.decide`, write the item's target through the guard,
  // and take `review.decide` where `branch.protected` would be.
  for (const t of ["review.decide", "review.merge", "review.close"] as const) {
    expect(requiredScopes(t, {}), t).toEqual(["review.decide"]);
    expect(ruleOf(t).writes, t).toEqual(["target"]);
    expect(ruleOf(t).protectedNeeds, t).toBe("review.decide");
    expect(WRITE_RPCS.has(t), t).toBe(true);
    expect(ruleOf(t).resolve, t).toEqual(["review"]);
  }
  // The policy is the owner's: human-only, confirmed, with a challenge field.
  expect(requiredScopes("review.policy", { projectId: "p" })).toEqual(["auth.admin"]);
  expect(needsConfirmation("review.policy", { projectId: "p" })).toBe(true);
  expect(FinRpcs.requests.has("review.policy")).toBe(true);
  for (const t of ["review.request", "review.comment", "review.refresh", "review.list", "review.get", "review.watch", "review.policy.get"] as const) {
    expect(WRITE_RPCS.has(t), t).toBe(false);
  }
  // Only the review rules, `history.drop` and nothing else declare `protectedNeeds`.
  const needs = (Object.keys(RPC_SCOPES) as Array<keyof typeof RPC_SCOPES>).filter((t) => ruleOf(t).protectedNeeds !== undefined).sort();
  expect(needs).toEqual(["history.drop", "review.close", "review.decide", "review.merge"]);
  expect(STREAM_RPCS.filter((t) => t.startsWith("review."))).toEqual(["review.watch"]);
  // The review feature module carries `history.drop` too (`rpc/review.ts`).
  expect(REVIEW_RPCS.map((r) => r._tag).sort()).toEqual([...Object.keys(RPC_SCOPES).filter((t) => t.startsWith("review.")), "history.drop"].sort());
});

test("history_drop_scopes_follow_protection (5E Decision 17)", () => {
  const p = { projectId: "p", txId: "t", author: "a", from: "try", into: "main", drops: ["x"] };
  expect(requiredScopes("history.drop", p, { protectedTarget: true })).toEqual(["project.read", "review.decide"]);
  expect(requiredScopes("history.drop", p, { protectedTarget: false })).toEqual(["project.read", "project.write"]);
  expect(requiredScopes("history.drop", p, {})).toEqual(["project.read", "project.write"]);
  expect(ruleOf("history.drop").writes).toEqual(["into"]);
  // No human-only scope: `fin` (local) drops without a typed code.
  expect(needsConfirmation("history.drop", p, { protectedTarget: true })).toBe(false);
  // `local` keeps both scopes (owner decision 5); an agent holds neither by default.
  for (const s of ["review.decide", "project.write"] as const) expect(defaultScopes("local")).toContain(s);
});

/** Whether a payload schema (any union member) has an optional top-level `branch`. */
function optionalBranch(schema: unknown): boolean {
  const s = schema as { fields?: Record<string, { ast?: { context?: { isOptional?: boolean } } }>; members?: unknown[] };
  if (s.members !== undefined) return s.members.some(optionalBranch);
  return s.fields?.["branch"]?.ast?.context?.isOptional === true;
}

test("branch_default_is_declared_where_a_call_may_omit_its_branch (#501)", () => {
  const declared = Object.entries(RPC_SCOPES).flatMap(([tag, rule]) => ((rule as { branchDefault?: string }).branchDefault === undefined ? [] : [tag]));
  const optional = [...FinRpcs.requests.keys()].filter((tag) => optionalBranch((FinRpcs.requests.get(tag) as unknown as { payloadSchema: unknown }).payloadSchema));
  expect(declared.sort()).toEqual(optional.sort());
  expect(declared.sort()).toEqual(
    [
      "analysis.get",
      "analysis.run",
      "analysis.status",
      "asset.probe",
      "eval.audio",
      "eval.frame",
      "fonts.url",
      "media.frames",
      "media.listen",
      "media.look",
      "media.pcm",
      "media.previewFrames",
      "media.probeDeep",
      "media.proxy",
      "media.proxy.status",
      "media.render",
      "media.svgVerdict",
      "media.templateVerdict",
      "media.thumbs",
      "media.url",
      "media.waveform",
      "plugin.command.run",
      "plugin.file.run",
      "plugin.ui.actions",
      "plugin.ui.card",
      "plugin.ui.render",
      "project.takeover",
    ].sort(),
  );
  for (const tag of declared) expect((RPC_SCOPES as Record<string, { branchDefault?: string }>)[tag]!.branchDefault, tag).toBe("main");
});

/** A payload schema's top-level field (any union member): absent, required or optional. */
function fieldOf(schema: unknown, name: string): "absent" | "required" | "optional" {
  const s = schema as { fields?: Record<string, { ast?: { context?: { isOptional?: boolean } } }>; members?: unknown[] };
  if (s.members !== undefined) {
    const each = s.members.map((m) => fieldOf(m, name));
    return each.includes("optional") ? "optional" : each.includes("required") ? "required" : "absent";
  }
  const f = s.fields?.[name];
  return f === undefined ? "absent" : f.ast?.context?.isOptional === true ? "optional" : "required";
}

test("branch_fields_name_payload_fields_and_default_exactly_the_optional_ones (#533)", () => {
  const declared = Object.entries(RPC_SCOPES).flatMap(([tag, rule]) => {
    const r = rule as RpcRule;
    return r.branchFields === undefined ? [] : [[tag, r] as const];
  });
  expect(declared.map(([t]) => t)).toEqual(["review.request"]);
  for (const [tag, r] of declared) {
    const schema = (FinRpcs.requests.get(tag) as unknown as { payloadSchema: unknown }).payloadSchema;
    for (const f of r.branchFields!) {
      const shape = fieldOf(schema, f.field);
      expect(shape, `${tag}.${f.field}`).not.toBe("absent");
      expect(f.default !== undefined, `${tag}.${f.field} has a default exactly when optional`).toBe(shape === "optional");
      // Read for `where.branch` only: never a field the policy stage limits.
      expect([...(r.writes ?? []), ...(r.targets ?? [])], `${tag}.${f.field}`).not.toContain(f.field);
    }
  }
  expect(ruleOf("review.request").branchFields).toEqual([{ field: "source" }, { field: "into", default: "main" }]);
  // Who may request a review is unchanged: no write, no target, not a writer.
  expect(ruleOf("review.request").writes).toBeUndefined();
  expect(ruleOf("review.request").targets).toBeUndefined();
  expect(WRITE_RPCS.has("review.request")).toBe(false);
});

// Arch D53 (#309): rules name who may call them; no rule spells a kind list.
test("no rule names a kind list", () => {
  for (const [tag, rule] of Object.entries(RPC_SCOPES)) {
    expect(Object.keys(rule), tag).not.toContain("kinds");
    const only = (rule as { only?: string }).only;
    if (only !== undefined) expect(Object.keys(RULE_WHO), tag).toContain(only);
  }
  expect(Object.values(RPC_SCOPES).filter((r) => (r as { only?: string }).only !== undefined)).toHaveLength(35);
});

/** The chain's stage-2 answer (`chain/authorize.ts`, in its order), spelled out from the kind lists. */
function chainStage2(p: Principal, tag: keyof typeof RPC_SCOPES, payload: unknown): boolean {
  const r = ruleOf(tag);
  if (r.only !== undefined && !RULE_WHO[r.only].kinds.includes(p.kind)) return false;
  if (p.kind !== "device" && r.deviceOnly?.(payload as never) === true) return false;
  const required = requiredScopes(tag, payload);
  if (!p.human && required.some((s) => HUMAN_ONLY.has(s))) return false;
  return required.every((s) => p.scopes.includes(s));
}

test("mayCall agrees with the chain's stage-2 answer", () => {
  const people = new Set(["local", "console", "device"]);
  const principals: Principal[] = PrincipalKind.literals.flatMap((kind) => [
    { kind, id: `${kind}-1`, scopes: SCOPES, projects: "*", branches: "*", human: people.has(kind) },
    { kind, id: `${kind}-2`, scopes: defaultScopes(kind), projects: "*", branches: "*", human: people.has(kind) },
  ]);
  const training = { purpose: "training", value: "on" };
  let refused = 0;
  for (const tag of Object.keys(RPC_SCOPES) as (keyof typeof RPC_SCOPES)[]) {
    for (const p of principals) {
      for (const payload of tag === "diagnostics.consent" ? [{}, training] : [{}]) {
        const want = chainStage2(p, tag, payload);
        expect(mayCall(p, tag, payload), `${tag} × ${p.id} ${JSON.stringify(payload)}`).toBe(want);
        if (!want) refused += 1;
      }
    }
  }
  expect(refused).toBeGreaterThan(0);
  // The device-only payload: a device may send it, the console (which holds every scope) may not.
  const as = (kind: Principal["kind"]): Principal => ({ kind, id: kind, scopes: SCOPES, projects: "*", branches: "*", human: true });
  expect(mayCall(as("device"), "diagnostics.consent", training)).toBe(true);
  expect(mayCall(as("console"), "diagnostics.consent", training)).toBe(false);
  expect(mayCall(as("console"), "diagnostics.consent", { ...training, value: "off" })).toBe(true);
  // A rule predicate refuses whatever scopes are held.
  expect(mayCall(as("console"), "agent.self", {})).toBe(false);
  expect(mayCall({ ...as("agent"), human: false }, "agent.self", {})).toBe(true);
});

test("a principal decodes with and without a subject; encoded without one it has no subject key", () => {
  // On the wire every one is `["*"]`; in memory `"*"`; the person is `subjectId` on the wire (#571).
  const base = { kind: "local", id: "local", scopes: ["project.read"], projects: ["*"], branches: ["*"], human: true };
  const mem = { ...base, projects: "*", branches: "*" };
  const decode = Schema.decodeUnknownSync(PrincipalSchema);
  const encode = Schema.encodeSync(PrincipalSchema);
  expect(decode({ ...base, subjectId: "owner" })).toEqual({ ...mem, subject: "owner" });
  const bare = decode(base);
  expect(bare).toEqual(mem);
  expect(Object.keys(encode(bare))).not.toContain("subjectId");
  expect(encode(decode({ ...base, subjectId: "owner" }))).toEqual({ ...base, subjectId: "owner" });
  expect(() => decode({ ...base, projects: "*" })).toThrow();
  expect(() => decode({ ...base, projects: ["*", "p1"] })).toThrow();
  expect(() => decode({ ...base, subjectId: "Owner" })).toThrow();
});

test("a subject is refused on a principal that is no person's, kept on a person's (arch D53)", () => {
  const decode = Schema.decodeUnknownSync(PrincipalSchema);
  const encode = Schema.encodeSync(PrincipalSchema);
  const of = (kind: string, subject?: string) => ({ kind, id: kind, scopes: [], projects: ["*"], branches: ["*"], human: false, ...(subject === undefined ? {} : { subjectId: subject }) });
  for (const kind of ["local", "console", "device"]) expect(encode(decode(of(kind, "owner")))).toEqual(of(kind, "owner"));
  for (const kind of ["anonymous", "agent", "mcp", "plugin"]) {
    expect(decode(of(kind))).toEqual({ ...of(kind), projects: "*", branches: "*" });
    expect(() => decode(of(kind, "owner"))).toThrow(/subject/);
    expect(() => encode({ ...of(kind), subject: "owner", projects: "*", branches: "*" } as Principal)).toThrow(/subject/);
  }
});
