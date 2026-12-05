// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run `pnpm regen`.
import type { RpcPayloads, RpcTag } from "./rpc.ts";

/** The closed scope vocabulary (src/scope-names.ts). */
export const SCOPES = ["public", "server.read", "project.read", "project.create", "project.write", "project.admin", "project.ingest", "project.confirm", "fonts.fetch", "branch.protected", "review.write", "review.decide", "jobs.read", "jobs.submit", "jobs.control", "library.read", "library.scan", "library.admin", "diagnostics.read", "diagnostics.record", "diagnostics.admin", "settings.admin", "auth.admin", "plugin.read", "plugin.install", "plugin.admin", "plugin.suggest", "agent.read", "agent.run", "agent.approve", "agent.admin"] as const;
export type Scope = (typeof SCOPES)[number];

/** Scopes only a person holds. */
export const HUMAN_ONLY: ReadonlySet<Scope> = new Set<Scope>(["project.ingest", "project.confirm", "library.admin", "diagnostics.admin", "settings.admin", "auth.admin", "plugin.install", "plugin.admin", "agent.approve", "agent.admin"]);

export const PRINCIPAL_KINDS = ["anonymous", "local", "console", "device", "agent", "mcp", "plugin"] as const;
export type PrincipalKind = (typeof PRINCIPAL_KINDS)[number];

/** Who a rule admits whatever scopes they hold (`only`), by name: the kinds (src/principal-is.ts `RULE_WHO`). */
export const RULE_WHO = {
  sessionDrivers: ["local", "console", "device"],
  childDrivers: ["local", "console", "device", "agent"],
  sessionOwn: ["agent"],
  people: ["console", "device"],
  consoleOnly: ["console"],
  pairedDevices: ["device"],
} as const satisfies Record<string, ReadonlyArray<PrincipalKind>>;
export type RuleWho = keyof typeof RULE_WHO;

/**
 * A payload field naming a branch the call acts on, read for command rules' `where.branch` only
 * (#533, #534): never limited by the policy stage as `writes`/`targets` are. `default`: the
 * branch the handler reads when the field is absent (set exactly on the optional fields).
 */
export interface BranchField {
  readonly field: string;
  readonly default?: "main";
}

/** Resolved facts an escalation (and the policy stage) may read. */
export interface RuleFacts {
  /** `project.open`: the folder's project is already open on this server (attaching). */
  readonly attached?: boolean;
  /**
   * A project the call names by id is not open here, so serving it reopens it from disk
   * (taking its lease): that needs `project.write` whatever the RPC's own scopes (Decision 15).
   */
  readonly reopens?: boolean;
  /**
   * `projectReach`: a project the call names is not open here, so it is served from its indexed
   * folder without a reopen. Adds no scope; the authoriser checks that folder against a device's
   * allowed roots as it checks a reopened one's (8I Task 10 re-review).
   */
  readonly indexedDir?: boolean;
  /**
   * `projectReach`: the folder of each project the call names, captured at resolution as its
   * canonical path (the open project's, else its indexed one, which the authoriser checks against
   * a device's roots exactly as captured). The
   * handler reads and writes that folder and never looks the project up again (the index may
   * change while the call waits); a project with none captured is read as having no folder.
   */
  readonly projectDirs?: Readonly<Record<string, string>>;
  /** `jobs.submit`: the scopes of the kind named, a kind clients may submit (5C-2 Decision 5). */
  readonly kindScopes?: ReadonlyArray<Scope>;
  /**
   * The job a call names, as the caller sees it (5C-2 Decision 4): `own`, `other` (another
   * owner's, visible through `jobs.control`) or `none` (unknown, or not visible to the caller).
   */
  readonly job?: "own" | "other" | "none";
  /**
   * The branch a call with `protectedNeeds` writes into (`into`, or a review item's target) is
   * protected by the project's policy (5E Decision 17); absent when it could not be resolved.
   */
  readonly protectedTarget?: boolean;
  /**
   * `plugin.command.run`: the named command of an enabled plugin returns a transaction (its
   * manifest's `writes`), so running it needs `project.write` (8B Task 9). Absent for a name
   * that resolves to no command (the handler answers `PLUGIN_NOT_FOUND`).
   */
  readonly commandWrites?: boolean;
  /**
   * `jobs.submit`: the submitted kind's `KindSpec.branchFields` (fields of `params`), for a kind
   * clients may submit (#534); command rules read them for `where.branch`.
   */
  readonly kindBranchFields?: ReadonlyArray<BranchField>;
}

/** What the page's `mayCall` reads of RPC `T`'s rule; its functions are the server's own text, over the wire payload. */
export interface PageRule<T extends RpcTag> {
  readonly scopes: ReadonlyArray<Scope>;
  readonly only?: RuleWho;
  readonly escalate?: (payload: RpcPayloads[T], facts: RuleFacts) => ReadonlyArray<Scope>;
  readonly deviceOnly?: (payload: RpcPayloads[T]) => boolean;
}

const jobControl = (facts: RuleFacts): ReadonlyArray<Scope> => (facts.job === "other" ? ["jobs.control"] : ["jobs.submit"]);

const LIBRARY_ADMIN_FIELDS = ["hydrate", "bandwidthMiBs", "acceptVolume", "acceptUnmounted", "acceptEmptyRoot", "aliases"] as const;

function isDryRunCommit(payload: unknown): boolean {
  return payload !== null && typeof payload === "object" && (payload as { readonly dryRun?: unknown }).dryRun === true;
}

/** Every RPC's rule, by tag. */
export const RPC_RULES: { readonly [T in RpcTag]: PageRule<T> } = {
  "agent.session.start": { scopes: ["agent.run"], only: "childDrivers", escalate: (p) => (p.mode === "plan" ? ["project.read"] : ["project.read", "project.write"]) },
  "agent.session.prompt": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.steer": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.interrupt": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.resume": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.end": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.wait": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.rollback": { scopes: ["agent.run"], only: "childDrivers" },
  "agent.session.list": { scopes: ["agent.read"] },
  "agent.session.get": { scopes: ["agent.read"] },
  "agent.session.delete": { scopes: ["agent.admin"], only: "sessionDrivers" },
  "agent.watch": { scopes: ["agent.read"] },
  "agent.approval.list": { scopes: ["agent.read"] },
  "agent.approval.answer": { scopes: ["agent.approve"] },
  "agent.approval.wait": { scopes: ["agent.read"], only: "childDrivers" },
  "agent.providers": { scopes: ["server.read"] },
  "agent.self": { scopes: ["project.read"], only: "sessionOwn" },
  "agent.self.try": { scopes: ["project.write"], only: "sessionOwn" },
  "agent.context": { scopes: ["project.read"] },
  "agent.note": { scopes: ["project.read"] },
  "agent.guide": { scopes: ["project.read"] },
  "agent.rules.list": { scopes: ["agent.read"] },
  "agent.rules.add": { scopes: ["agent.admin"], only: "people" },
  "agent.rules.remove": { scopes: ["agent.admin"], only: "people" },
  "agent.rules.localize": { scopes: ["agent.admin"], only: "people" },
  "agent.project.trust": { scopes: ["agent.admin"], only: "people" },
  "agent.hooks.list": { scopes: ["agent.admin"], only: "people" },
  "agent.savedPrompt.list": { scopes: ["agent.read"] },
  "agent.savedPrompt.run": { scopes: ["agent.run", "project.read", "project.write"], only: "sessionDrivers" },
  "agent.key.set": { scopes: ["agent.admin"] },
  "agent.key.list": { scopes: ["agent.admin"] },
  "agent.key.remove": { scopes: ["agent.admin"] },
  "agent.local.set": { scopes: ["agent.admin"] },
  "agent.local.show": { scopes: ["agent.admin"] },
  "agent.local.test": { scopes: ["agent.admin"] },
  "agent.local.remove": { scopes: ["agent.admin"] },
  "agent.account.confirm": { scopes: ["agent.admin"], only: "consoleOnly" },
  "analysis.get": { scopes: ["project.read"] },
  "analysis.marks": { scopes: ["project.read"] },
  "analysis.run": { scopes: ["project.read", "jobs.submit"] },
  "analysis.runLibrary": { scopes: ["library.read", "jobs.submit"] },
  "analysis.status": { scopes: ["project.read"], escalate: (p) => (p.projectId === undefined ? ["library.read"] : []) },
  "auth.prove": { scopes: ["public"] },
  "auth.ticket": { scopes: ["server.read"] },
  "auth.whoami": { scopes: ["server.read"] },
  "auth.revokeSelf": { scopes: ["server.read"] },
  "console.challenge": { scopes: ["auth.admin"] },
  "auth.audit.list": { scopes: ["auth.admin"] },
  "auth.audit.purge": { scopes: ["auth.admin"] },
  "auth.credential.mint": { scopes: ["auth.admin"] },
  "auth.credential.list": { scopes: ["auth.admin"] },
  "auth.credential.revoke": { scopes: ["auth.admin"] },
  "auth.credential.rotateMaster": { scopes: ["auth.admin"] },
  "customise.get": { scopes: ["project.read"], escalate: (p) => (p.projectId === undefined ? ["server.read"] : []) },
  "customise.names": { scopes: ["project.read"], escalate: (p) => (p.projectId === undefined ? ["server.read"] : []) },
  "customise.set": { scopes: ["settings.admin"] },
  "auth.pair.offer": { scopes: ["auth.admin"] },
  "auth.pair.approve": { scopes: ["auth.admin"] },
  "auth.pair.reject": { scopes: ["auth.admin"] },
  "auth.pair.pending": { scopes: ["auth.admin"] },
  "auth.device.list": { scopes: ["auth.admin"] },
  "auth.device.rename": { scopes: ["auth.admin"] },
  "auth.device.revoke": { scopes: ["auth.admin"] },
  "auth.devices.watch": { scopes: ["auth.admin"] },
  "env.describe": { scopes: ["server.read"] },
  "env.name": { scopes: ["auth.admin"] },
  "env.adopt": { scopes: ["auth.admin"] },
  "env.reset": { scopes: ["auth.admin"] },
  "env.rotateIdentity": { scopes: ["auth.admin"] },
  "settings.write": { scopes: ["settings.admin"] },
  "diagnostics.status": { scopes: ["diagnostics.read"] },
  "diagnostics.export": { scopes: ["diagnostics.read"], escalate: (p) => (p.content === true ? ["diagnostics.admin"] : []) },
  "diagnostics.purge": { scopes: ["diagnostics.admin"] },
  "diagnostics.project": { scopes: ["diagnostics.read"], escalate: (p) => (p.collect === "default" ? ["diagnostics.admin"] : []) },
  "diagnostics.consent": { scopes: ["diagnostics.admin"], deviceOnly: (p) => p.purpose === "training" && p.value === "on" },
  "diagnostics.record": { scopes: ["diagnostics.record"] },
  "branch.create": { scopes: ["project.write"] },
  "branch.list": { scopes: ["project.read"] },
  "branch.set": { scopes: ["project.write"] },
  "history.undo": { scopes: ["project.write"] },
  "history.redo": { scopes: ["project.write"] },
  "history.checkpoint": { scopes: ["project.write"] },
  "history.merge": { scopes: ["project.write"] },
  "history.cherryPick": { scopes: ["project.write"] },
  "history.revert": { scopes: ["project.write"] },
  "history.log": { scopes: ["project.read"] },
  "branch.seen": { scopes: ["project.read"] },
  "branch.seen.ack": { scopes: ["project.read"] },
  "ingest.begin": { scopes: ["project.ingest"], only: "pairedDevices" },
  "ingest.resume": { scopes: ["project.ingest"], only: "pairedDevices" },
  "ingest.status": { scopes: ["project.ingest"], only: "pairedDevices" },
  "ingest.list": { scopes: ["project.ingest"], only: "pairedDevices" },
  "ingest.cancel": { scopes: ["project.ingest"], only: "pairedDevices" },
  "jobs.submit": { scopes: ["jobs.submit"], escalate: (_, facts) => facts.kindScopes ?? [] },
  "jobs.get": { scopes: ["jobs.read"] },
  "jobs.list": { scopes: ["jobs.read"] },
  "jobs.wait": { scopes: ["jobs.read"] },
  "jobs.watch": { scopes: ["jobs.read"] },
  "jobs.cancel": { scopes: ["jobs.read"], escalate: (_, facts) => jobControl(facts) },
  "jobs.pause": { scopes: ["jobs.read"], escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)) },
  "jobs.resume": { scopes: ["jobs.read"], escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)) },
  "jobs.workers": { scopes: ["jobs.control"] },
  "library.add": { scopes: ["library.admin"] },
  "library.remove": { scopes: ["library.admin"] },
  "library.set": { scopes: ["library.scan"], escalate: (p) => (LIBRARY_ADMIN_FIELDS.some((f) => p[f] !== undefined) ? ["library.admin"] : []) },
  "library.list": { scopes: ["library.read"] },
  "library.status": { scopes: ["library.read"] },
  "library.files": { scopes: ["library.read"] },
  "library.file": { scopes: ["library.read"] },
  "library.search": { scopes: ["library.read"] },
  "library.lookup": { scopes: ["library.read"], escalate: (p) => (p.hashCandidates === true ? ["library.scan", "jobs.submit"] : []) },
  "library.scan": { scopes: ["library.scan", "jobs.submit"] },
  "library.watch": { scopes: ["library.read"] },
  "media.look": { scopes: ["project.read", "jobs.submit"], escalate: (p) => (p.out === undefined ? [] : ["project.write"]) },
  "media.capabilities": { scopes: ["server.read"] },
  "media.cache.status": { scopes: ["server.read"] },
  "media.cache.gc": { scopes: ["settings.admin"] },
  "media.url": { scopes: ["project.read"] },
  "media.probeDeep": { scopes: ["project.read", "jobs.submit"] },
  "media.proxy": { scopes: ["project.read", "jobs.submit"] },
  "media.proxy.status": { scopes: ["project.read"] },
  "media.previewFrames": { scopes: ["project.read", "jobs.submit"] },
  "media.thumbs": { scopes: ["project.read", "jobs.submit"] },
  "media.frames": { scopes: ["project.read", "jobs.submit"] },
  "media.pcm": { scopes: ["project.read", "jobs.submit"] },
  "media.waveform": { scopes: ["project.read", "jobs.submit"] },
  "media.listen": { scopes: ["project.read", "jobs.submit"] },
  "media.render": { scopes: ["project.read", "jobs.submit"], escalate: (p) => (p.out === undefined && p.overwrite !== true ? [] : ["project.write"]) },
  "media.templates": { scopes: ["server.read"] },
  "media.matte.encode": { scopes: ["project.write", "jobs.submit"] },
  "media.svgVerdict": { scopes: ["project.read"] },
  "media.templateVerdict": { scopes: ["project.read"] },
  "media.folder.map": { scopes: ["library.admin"] },
  "fonts.url": { scopes: ["project.read"] },
  "asset.reprobe": { scopes: ["project.write"], escalate: (p) => (p.deep === true ? (["jobs.submit"] as const) : []) },
  "asset.hash": { scopes: ["project.write"] },
  "media.refresh": { scopes: ["project.write"] },
  "asset.relink": { scopes: ["project.write"] },
  "asset.probe": { scopes: ["project.write"] },
  "eval.frame": { scopes: ["project.read"] },
  "eval.audio": { scopes: ["project.read"] },
  "fonts.catalog": { scopes: ["server.read"] },
  "fonts.status": { scopes: ["server.read"] },
  "fonts.fetch": { scopes: ["fonts.fetch"] },
  "fonts.plan": { scopes: ["project.read"] },
  "models.list": { scopes: ["server.read"] },
  "models.fetch": { scopes: ["jobs.submit"] },
  "models.watch": { scopes: ["server.read"] },
  "models.rm": { scopes: ["plugin.admin"] },
  "models.choose": { scopes: ["plugin.admin"] },
  "plugin.file.list": { scopes: ["project.read"] },
  "plugin.file.run": { scopes: ["project.read", "jobs.submit"], escalate: (p, facts) => (facts.commandWrites === true || p.out !== undefined ? ["project.write"] : []) },
  "plugin.ui.contributions": { scopes: ["project.read"], only: "people" },
  "plugin.ui.render": { scopes: ["project.read"], only: "people" },
  "plugin.ui.reveal": { scopes: ["project.read"] },
  "plugin.ui.subscribe": { scopes: ["project.read"], only: "people" },
  "plugin.ui.subscribe.update": { scopes: ["project.read"], only: "people" },
  "plugin.ui.actions": { scopes: ["project.read"], only: "people" },
  "plugin.ui.card": { scopes: ["project.read"], only: "people" },
  "plugin.ui.act": { scopes: ["project.read"], only: "people" },
  "plugin.ui.confirm": { scopes: ["project.read"], only: "people" },
  "plugin.ui.edit.set": { scopes: ["project.write"], only: "people" },
  "plugin.ui.edit.list": { scopes: ["project.read"], only: "people" },
  "registry.list": { scopes: ["plugin.read"] },
  "registry.status": { scopes: ["plugin.read"] },
  "registry.add": { scopes: ["plugin.admin"] },
  "registry.remove": { scopes: ["plugin.admin"] },
  "registry.forget": { scopes: ["plugin.admin"] },
  "registry.refresh": { scopes: ["plugin.read"] },
  "plugin.list": { scopes: ["plugin.read"] },
  "plugin.search": { scopes: ["plugin.read"] },
  "plugin.info": { scopes: ["plugin.read"] },
  "plugin.content.get": { scopes: ["plugin.read"] },
  "plugin.plan": { scopes: ["plugin.read"], escalate: (p) => (p.allowDowngrade === true ? ["plugin.install"] : []) },
  "plugin.discard": { scopes: ["plugin.read"] },
  "plugin.install": { scopes: ["plugin.install"] },
  "plugin.remove": { scopes: ["plugin.install"] },
  "plugin.enable": { scopes: ["plugin.admin"] },
  "plugin.disable": { scopes: ["plugin.admin"] },
  "plugin.agents.set": { scopes: ["plugin.admin"] },
  "plugin.suggest": { scopes: ["plugin.suggest", "project.read"] },
  "plugin.commands": { scopes: ["project.read"] },
  "plugin.command.run": { scopes: ["project.read"], escalate: (_, facts) => (facts.commandWrites === true ? ["project.write"] : []) },
  "plugin.project.set": { scopes: ["plugin.admin"] },
  "plugin.project.list": { scopes: ["plugin.read"] },
  "presence.subscribe": { scopes: ["project.read"] },
  "presence.update": { scopes: ["project.read"], escalate: (p) => (p.state?.drag !== undefined ? ["project.write"] : []) },
  "project.create": { scopes: ["project.create"] },
  "project.list": { scopes: ["project.read"] },
  "project.open": { scopes: ["project.read"], escalate: (p, facts) => [...(facts.attached === true ? [] : (["project.write"] as const)), ...(p.relocate === true ? (["project.confirm"] as const) : [])] },
  "tx.commit": { scopes: ["project.read"], escalate: (p) => (isDryRunCommit(p) ? [] : ["project.write"]) },
  "snapshot.get": { scopes: ["project.read"] },
  "ops.subscribe": { scopes: ["project.read"] },
  "patches.subscribe": { scopes: ["project.read"] },
  "project.status": { scopes: ["project.read"] },
  "project.close": { scopes: ["project.admin"] },
  "project.takeover": { scopes: ["project.admin"], escalate: (p) => (p.confirm ? ["project.confirm"] : []) },
  "project.verify": { scopes: ["project.read"] },
  "project.rebuild": { scopes: ["project.admin"] },
  "project.compact": { scopes: ["project.admin"] },
  "project.recover": { scopes: ["project.admin"] },
  "project.acknowledgeRewind": { scopes: ["project.write"] },
  "project.acknowledgeSalvage": { scopes: ["project.write"] },
  "project.events": { scopes: ["project.read"] },
  "tx.get": { scopes: ["project.read"] },
  "history.drop": { scopes: ["project.read"], escalate: (_, facts) => (facts.protectedTarget === true ? ["review.decide"] : ["project.write"]) },
  "review.request": { scopes: ["review.write"] },
  "review.comment": { scopes: ["review.write"] },
  "review.refresh": { scopes: ["review.write"] },
  "review.list": { scopes: ["project.read"] },
  "review.get": { scopes: ["project.read"] },
  "review.watch": { scopes: ["project.read"] },
  "review.decide": { scopes: ["review.decide"] },
  "review.merge": { scopes: ["review.decide"] },
  "review.close": { scopes: ["review.decide"] },
  "review.policy": { scopes: ["auth.admin"] },
  "review.policy.get": { scopes: ["project.read"] },
  "server.hello": { scopes: ["public"] },
  "server.status": { scopes: ["server.read"] },
  "server.stop": { scopes: ["auth.admin"] },
  "training.closedTargets.get": { scopes: ["server.read"] },
  "training.closedTargets.set": { scopes: ["settings.admin"] },
  "workspace.list": { scopes: ["project.read"] },
  "workspace.gc": { scopes: ["project.read"], escalate: () => ["project.write"] },
  "workspace.watch": { scopes: ["project.read"], only: "sessionDrivers" },
};

/** The RPCs whose answer is a stream. */
export const STREAM_TAGS: ReadonlyArray<RpcTag> = ["agent.watch", "auth.pair.pending", "auth.devices.watch", "jobs.watch", "library.watch", "models.watch", "plugin.ui.subscribe", "presence.subscribe", "ops.subscribe", "patches.subscribe", "project.events", "review.watch", "workspace.watch"];
