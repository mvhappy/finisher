// The security audit log's records (spec §3.3, plan 5A Decision 4). Rows live in
// `control.db` `audit`; they are read only by the owner (`auth.audit.list`, Task 8).
import { Schema } from "effect";
import { PLATFORMS, ROUTE_KINDS, SETTINGS_PATHS } from "./devices.ts";
import { HookEvent, HookLayer } from "./hooks.ts";
import { ROLE_ID_PATTERN } from "./reviews.ts";

/**
 * Every audit kind (spec §3.3); the six after `console.refused` are reserved for sub-projects 7
 * and 8, the `plugin.*` and `registry.*` kinds are sub-project 8's (8A Decision 28), and
 * `agent.rule.*` and `agent.project.trust` are 7B's (Decisions 7 and 12).
 */
export const AUDIT_KINDS = [
  "auth.fail",
  "auth.denied",
  // Reserved: 5A Task 3 audited unproved connections run as `local` under it; since Task 4 no
  // connection runs unproved, so nothing writes it. Kept so that rows written then still read.
  "auth.legacy",
  "auth.ticket",
  "credential.mint",
  "credential.revoke",
  "credential.expire",
  // A new `credential.master` (review of 5A Tasks 8–9, M3): `count` credentials ended with it.
  "credential.rotateMaster",
  "pair.offer",
  "pair.redeem",
  "pair.approve",
  "pair.reject",
  "pair.expire",
  "device.revoke",
  "device.rename",
  "consent.change",
  "diagnostics.purge",
  "settings.write",
  "project.takeoverConfirmed",
  "project.relocated",
  "listener.start",
  "listener.stop",
  "env.moved",
  "env.adopted",
  "env.reset",
  // A new identity key for the environment (5B Decision 30): every device was revoked with it.
  "identity.rotate",
  "control.reset",
  "library.add",
  "library.remove",
  "library.set",
  // The owner mapped a linked folder (arch D40, #641): `media.folder.map` added its row or moved it.
  "media.folder.map",
  "history.drop",
  "review.merge",
  // The owner changed a project's branch policy (5E Decision 18): the old and the new, as ids and booleans.
  "review.policy",
  "console.refused",
  // The owner purged the audit log (5A Task 8): written after the purge, with its count.
  "audit.purge",
  "grant",
  "approval",
  "hook.block",
  "hook.modify",
  "sandbox.violation",
  "plugin.install",
  "plugin.update",
  "plugin.remove",
  "plugin.enable",
  "plugin.disable",
  "plugin.revoke",
  "plugin.grant",
  // A code plugin stopped after three crashes in ten minutes (sp8b Task 5).
  "plugin.crashLoop",
  // "Agents may call this plugin unasked" (8J Task 2): set by a person (`plugin.agents.set`, an
  // install's tick) or automatically (a bundled install's preset, a widening update's reset).
  "plugin.agents",
  // A person switched a plugin off for one project that guards a blocking event (8I Task 11b,
  // `plugin.project.set`): its hooks stop there; `{rpc, pluginId, projectId, hooks: true}`.
  "plugin.project.disable",
  // "Let this plugin's surfaces edit this project" set or cleared by a person (8K Task 10,
  // `plugin.ui.edit.set`); `{rpc, pluginId, projectId, allow}`.
  "plugin.uiEdit",
  "registry.add",
  "registry.remove",
  "registry.trust",
  "registry.forget",
  "registry.verifyFail",
  // Command rules (7B Decisions 7 and 12): a `local` rule added (by a person, or a remembered
  // answer: `from`) or removed, and a project's rules file trusted (its `rulesHash`, and the `promptsHash` of its saved prompts).
  "agent.rule.add",
  "agent.rule.remove",
  "agent.project.trust",
  // A customisation layer written by a person (8I Task 10, `customise.set`): the layer, the key and
  // the project; the value only for an unguarded key, and only as a word, a number or a ref.
  "customise.set",
  // A workspace gc that deleted (7G Task 11, Decision 13): its project, how many files and bytes
  // went and how many were skipped; never a path.
  "workspace.gc",
  // Remote ingest (plan 2026-11-28-remote-ingest): an upload session began, was placed, failed,
  // expired or was cancelled; its id, device, project and declared size, never a file name.
  "ingest.begin",
  "ingest.done",
  "ingest.failed",
  "ingest.expired",
  "ingest.cancel",
] as const;

export const AuditKindSchema = Schema.Literals(AUDIT_KINDS);
export type AuditKind = typeof AuditKindSchema.Type;

/** `pending`: a request waits for a person's answer on a durable card (7B's `APPROVAL_PENDING`), not denied. */
/** `unknown`: a write whose outcome could not be known (8I Task 10: `customise.set` past the path worker's deadline; it may still land). */
export const AuditOutcomeSchema = Schema.Literals(["ok", "denied", "failed", "pending", "unknown"]);
export type AuditOutcome = typeof AuditOutcomeSchema.Type;

/**
 * One row. `count` > 1 only for aggregated `auth.fail` rows (one per credential kind and
 * remote address per minute). `details` never holds secrets, tokens, MACs, nonces, links,
 * paths or request payloads.
 */
/** On the wire its `id` is `seq` and `at` is `recordedAt` (#571: an id is a string, a time ends in `At`). */
export const AuditEntrySchema = Schema.Struct({
  id: Schema.Number,
  at: Schema.Number,
  kind: Schema.String,
  principalKind: Schema.String,
  principalId: Schema.String,
  credentialKind: Schema.optional(Schema.String),
  outcome: AuditOutcomeSchema,
  code: Schema.optional(Schema.String),
  remote: Schema.optional(Schema.String),
  count: Schema.Number,
  details: Schema.Record(Schema.String, Schema.Unknown),
}).pipe(Schema.encodeKeys({ id: "seq", at: "recordedAt" }));
export type AuditEntry = typeof AuditEntrySchema.Type;

// Closed `details` per kind (review of 5A Task 1): every kind takes only ids, RPC tags,
// scopes, rule and reason words and counts, so a name, a path or an address cannot slip into
// a row. Names (`deviceName`, `label`) are possible only for pairing, revocation and
// auth-failure kinds, addresses (`address`, and a local pipe client's `peer`) only for pairing
// and auth-failure kinds.

/** A dotted lowerCamel word: an RPC tag (`history.cherryPick`), a scope, a rule, a reason. */
const Word = Schema.String.check(Schema.isPattern(/^[a-z][a-zA-Z0-9]{0,47}(\.[a-z][a-zA-Z0-9]{0,47}){0,3}$/));
/** What an audit `Id` field takes: a ULID-shaped id. */
export const AUDIT_ID_PATTERN = /^[0-9A-Za-z]{26}$/;
/** What an auto merge's audited `verdictId` takes (5E Decision 19). */
export const AUDIT_VERDICT_ID_PATTERN = /^[0-9A-Za-z_-]{1,64}$/;

/** A ULID-shaped id (credentials, projects, devices). */
const Id = Schema.String.check(Schema.isPattern(AUDIT_ID_PATTERN));
/** An error code. */
const Code = Schema.String.check(Schema.isPattern(/^[A-Z][A-Z0-9_]{0,63}$/));
/** A person's text: a device name or credential label, ≤ 64 characters. */
const Name = Schema.String.check(Schema.isMaxLength(64));
/** A remote address (5B), ≤ 64 characters. */
const Address = Schema.String.check(Schema.isMaxLength(64));
/** An SPKI pin: `base64url(SHA-256(SubjectPublicKeyInfo))`, 43 characters (5B Decision 6). */
const Spki = Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{43}$/));
/** A Windows SID (`S-1-…`), never an account name. */
const Sid = Schema.String.check(Schema.isPattern(/^S-1-[0-9]+(-[0-9]+){0,15}$/));
/** The process and token user of a pipe client (5A Task 11), as the OS reports them. */
const Peer = Schema.Struct({ pid: Schema.optional(Schema.Int), sid: Schema.optional(Sid) });

const COMMON = {
  rpc: Schema.optional(Word),
  scope: Schema.optional(Word),
  scopes: Schema.optional(Schema.Array(Word)),
  rule: Schema.optional(Word),
  reason: Schema.optional(Word),
  purpose: Schema.optional(Word),
  value: Schema.optional(Word),
  code: Schema.optional(Code),
  credentialId: Schema.optional(Id),
  projectId: Schema.optional(Id),
  deviceId: Schema.optional(Id),
  count: Schema.optional(Schema.Int),
  /** `audit.purge`: the cutoff (ms) an owner's purge removed entries before. */
  before: Schema.optional(Schema.Int),
  /** The transport a connection came over (5A Task 3; `wss`: 5B's remote listener). */
  transport: Schema.optional(Schema.Literals(["socket", "pipe", "ws", "wss", "agentTcp"])),
};
// 5B: the remote listener (`listener.start {spki, mode, source}`), the environment
// (`env.reset {devices, credentials}`), `settings.write {path}` and `identity.rotate {reason,
// count}`. A route kind and a platform are closed words; never an address outside the
// address kinds, never a setting's value.
const SERVER = {
  spki: Schema.optional(Spki),
  mode: Schema.optional(Schema.Literals(["selfSigned", "files"])),
  source: Schema.optional(Schema.Literals(["env", "settings", "test"])),
  path: Schema.optional(Schema.Literals(SETTINGS_PATHS)),
  devices: Schema.optional(Schema.Int),
  credentials: Schema.optional(Schema.Int),
  platform: Schema.optional(Schema.Literals(PLATFORMS)),
  route: Schema.optional(Schema.Literals(ROUTE_KINDS)),
  // `settings.write {rpc: agent.account.confirm}` (7D Decision 19, 7E Task 1): a CLI's keyed account hashes, never a label
  // (`value` names the harness: `claudeCode|codex`, `.next`, `.taken`).
  accountHash: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9a-f]{8}$/))),
  previousHash: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9a-f]{8}$/))),
};
// `library.add|remove|set` (plan 5D Decision 49): the library's id, its storage kind and the
// field names a human-only `library.set` changed; never a library's name, root, alias or path.
const LIBRARY = {
  libraryId: Schema.optional(Id),
  storage: Schema.optional(Schema.Literals(["local", "network", "sync"])),
  fields: Schema.optional(Schema.Array(Word)),
};
// `media.folder.map` (arch D40, #641): the linked folder's id and, when a known one moved,
// `moved: true`; never its root or a path (as `library.*`).
const FOLDER = {
  folderId: Schema.optional(Id),
  moved: Schema.optional(Schema.Literal(true)),
};
// `ingest.*` (remote ingest): the session's id and declared size, beside `COMMON`'s
// `deviceId`, `projectId` and `code`; never the file's name or a path.
const INGEST = {
  sessionId: Schema.optional(Schema.String.check(Schema.isPattern(/^[a-z0-9_-]{1,64}$/))),
  bytes: Schema.optional(Schema.Int),
};
const NAMES = { deviceName: Schema.optional(Name), label: Schema.optional(Name) };
/** A plugin id (`@publisher/name`), a registry id and a version (8A Decision 28). */
const PluginIdWord = Schema.String.check(Schema.isPattern(/^@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}$/));
const RegistryIdWord = Schema.String.check(Schema.isPattern(/^[a-z0-9][a-z0-9-]{0,63}$/));
const VersionWord = Schema.String.check(Schema.isMaxLength(64), Schema.isPattern(/^[0-9][0-9A-Za-z.+-]*$/));
const Sha256Word = Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/));
/**
 * What `plugin.*` and `registry.*` rows may say: ids, a version, counts, a risk word, an error
 * code, a root's SHA-256 (`registry.forget`/`trust`) and the third-party-code acceptance. Never
 * a path, a publisher's name or a manifest field.
 */
const PLUGIN_FIELDS = {
  pluginId: Schema.optional(PluginIdWord),
  version: Schema.optional(VersionWord),
  registryId: Schema.optional(RegistryIdWord),
  rootSha256: Schema.optional(Sha256Word),
  permissionsAdded: Schema.optional(Schema.Int),
  /** An automatic change: an update a person's refresh took (widening nothing), a bundled install, a crash-loop stop (sp8b). */
  auto: Schema.optional(Schema.Boolean),
  /** The plan an install tried to use. */
  planId: Schema.optional(Schema.String.check(Schema.isMaxLength(64), Schema.isPattern(/^[0-9A-Za-z]+$/))),
  risk: Schema.optional(Schema.Literals(["low", "medium", "high"])),
  thirdPartyCode: Schema.optional(Schema.Struct({ accepted: Schema.Boolean, confined: Schema.Boolean })),
  /**
   * `plugin.agents`: the record now (`true` unasked, `false` ask), `reset` when an update's
   * widening set it to ask, and `dropped` when an update holding neither `net` nor `secrets`
   * cleared an unasked (8J Task 2 review).
   */
  unasked: Schema.optional(Schema.Boolean),
  reset: Schema.optional(Schema.Literal(true)),
  dropped: Schema.optional(Schema.Literal(true)),
  /** A library's crash loop (`plugin.crashLoop`, 8J Task 1); a project's is `projectId`. */
  libraryId: Schema.optional(Id),
};
const ADDRESS = { address: Schema.optional(Address), peer: Schema.optional(Peer) };
/**
 * What `agent.rule.*` and `agent.project.trust` rows may say: the rule's id and layer, the
 * session it is scoped to, the approval it was remembered from (`adopt`: adopted at a trust,
 * #687 P2), a trusted file's hash (the rules, prompts, hooks and project file's), the remembered file's hash and how many allows a trust adopted,
 * and whether a removal declined an adopted allow. Never the command pattern or a path (the
 * effect is `value`, the project `projectId`).
 */
const RULE_FIELDS = {
  ruleId: Schema.optional(Id),
  /** A hand-written rule id's reference (#744): the first 16 hex characters of its SHA-256, never the id's text. */
  ruleRef: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9a-f]{16}$/))),
  layer: Schema.optional(Schema.Literals(["managed", "local", "project", "user", "role"])),
  sessionId: Schema.optional(Id),
  from: Schema.optional(Schema.Union([Id, Schema.Literal("adopt")])),
  rulesHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
  rememberedHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
  adopted: Schema.optional(Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))),
  declined: Schema.optional(Schema.Literal(true)),
  promptsHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
  hooksHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
  /** The project's `finisher.customise.json` and the profile it names, when the trust bound it (8I Task 8). */
  customiseHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
};

/**
 * What a `customise.set` row may say (8I Task 10, fc §4.2): the layer written, the key (a kernel
 * key, a plugin's `@pub/name:<key>` or an alias `names.<kind>.<short>`), whether it was removed,
 * the project file's new hash and whether the project's trust moved to it. `value` only for an
 * unguarded key, and only a boolean, a number or a ref (`@pub/pack:<name>`, a content name,
 * `preset:<name>`): never a guarded key's value, a free string or a path.
 */
const CUSTOMISE_FIELDS = {
  layer: Schema.optional(Schema.Literals(["server", "user", "local", "project"])),
  key: Schema.optional(Schema.String.check(Schema.isMaxLength(200), Schema.isPattern(/^(?:@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}:[a-z][A-Za-z0-9]*(?:\.[a-z][A-Za-z0-9]*)*|names\.[a-z][A-Za-z0-9]*\.[a-z0-9][a-z0-9-]{0,63}|[a-z][A-Za-z0-9]*(?:\.[a-z][A-Za-z0-9:-]*)+)$/))),
  value: Schema.optional(
    Schema.Union([
      Schema.Boolean,
      Schema.Finite,
      Schema.String.check(Schema.isPattern(/^(?:@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}:|preset:)?[a-z0-9][a-z0-9-]{0,63}$/)),
    ]),
  ),
  removed: Schema.optional(Schema.Literal(true)),
  customiseHash: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/))),
  trustMoved: Schema.optional(Schema.Boolean),
};

/**
 * `history.drop {item?, count, records?, txId?, dropTx?, droppedBy?}`, `review.merge {item, protected,
 * auto}` (with `auto: true` also `snapshot`, `session?`, `verdicts`, `enabledBy`) and
 * `review.policy {old, new}` (`autoMergeRoles`, `autoMergeInto` since 7B Task 12; 5E Decisions 19, 26; the cancelled-drop fields: owner amendment to
 * Decision 13): a review item's id, counts, booleans and branch ids; never a title,
 * summary, comment or reason (review text is content).
 */
const TxWord = Schema.String.check(Schema.isPattern(/^[0-9A-Za-z._:-]{1,128}$/));
/** A branch id, tagged since U2 stage 1 (`br1_7kq3`, spec 4 §4.9.1). */
const BranchIdWord = Schema.String.check(Schema.isPattern(/^[0-9A-Za-z]{1,59}(_[0-9a-hjkmnp-tv-z]{4})?$/));
/** A role's qualified id (or, before 8J Task 5, its bare name), as `branch_policy.autoMerge.roles` holds it (7B Task 12). */
const RoleWord = Schema.String.check(Schema.isPattern(ROLE_ID_PATTERN), Schema.isMaxLength(200));
const PolicyWord = Schema.Struct({
  protected: Schema.Array(BranchIdWord),
  requireReview: Schema.Boolean,
  autoMerge: Schema.Boolean,
  /** The roles auto merge admits; absent: every role. */
  autoMergeRoles: Schema.optional(Schema.Array(RoleWord).check(Schema.isMaxLength(32))),
  /** The critics the gate accepts (8J Task 5): qualified ids and content hashes. */
  autoMergeCritics: Schema.optional(Schema.Array(Schema.Struct({ id: RoleWord, sha256: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)) })).check(Schema.isMaxLength(8))),
  /** The branch (id) auto merge merges into; absent: `main`. */
  autoMergeInto: Schema.optional(BranchIdWord),
});
/** A head's `txHash` (`blake3:<hex>`). */
const HashWord = Schema.String.check(Schema.isPattern(/^[0-9a-z]{1,16}:[0-9a-f]{1,128}$/));
/** The snapshot an auto merge was judged at (5E Decision 19): the heads' seqs and hashes. */
const SnapshotWord = Schema.Struct({
  sourceSeq: Schema.Int,
  sourceHash: Schema.optional(HashWord),
  targetSeq: Schema.Int,
  targetHash: Schema.optional(HashWord),
});
/** A QA-gate or critic verdict an auto merge relied on, by id. */
const VerdictWord = Schema.Struct({
  kind: Schema.Literals(["qa", "critic"]),
  verdictId: Schema.String.check(Schema.isPattern(AUDIT_VERDICT_ID_PATTERN)),
});
const REVIEW_FIELDS = {
  item: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9A-Za-z]{26}$/))),
  protected: Schema.optional(Schema.Boolean),
  auto: Schema.optional(Schema.Boolean),
  old: Schema.optional(PolicyWord),
  new: Schema.optional(PolicyWord),
  // The `drop` records of a review's one write (#375: a group of several past 4,096 ids).
  records: Schema.optional(Schema.Int),
  // A drop another principal made, cancelled by a reviewer's accept (owner, 2026-11-12): the
  // origin, the drop record and its author, as keys and credential ids (`other` otherwise).
  txId: Schema.optional(TxWord),
  dropTx: Schema.optional(TxWord),
  droppedBy: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:(?:agent|mcp|device|plugin|local|console):[0-9A-Za-z]{1,64}|other)$/))),
  // `review.merge {auto: true}` (Decision 19): the judged snapshot, the agent session, the
  // verdicts and the person who turned the policy on (a human principal's `<kind>:<id>`).
  snapshot: Schema.optional(SnapshotWord),
  session: Schema.optional(Id),
  verdicts: Schema.optional(Schema.Array(VerdictWord)),
  enabledBy: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:console|local|device):[0-9A-Za-z]{1,64}$/))),
};

/** What an `auth.denied` row may say besides: the card an ask opened (`APPROVAL_PENDING`, 7B Decision 8). */
const DENIAL_FIELDS = { approval: Schema.optional(Id) };

/**
 * `sandbox.violation` (spec §8.8; plan 7C Decision 24): what the launcher or the host observed,
 * for a session or a job: the operation, the profile and the kind of root it touched, never a
 * path (a keyed hash when one is needed).
 */
const SANDBOX = {
  session: Schema.optional(Id),
  jobId: Schema.optional(Id),
  op: Schema.optional(Word),
  profile: Schema.optional(Schema.Literals(["agent", "hook", "worker", "plugin"])),
  rootKind: Schema.optional(Word),
  pathHash: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9a-f]{16,64}$/))),
};

/**
 * `hook.block` (7F plan Task 1): the event, the hook (its id, `<layer>.unreadable` for a
 * layer that fails closed, `project.late` for a trusted project whose hooks were not read in
 * time (#781), or `.manifest`: a plugin's stand-in while its manifest cannot be read
 * or its store folder is gone, #192) and its layer, the session and project, and `after: true` for a
 * `PostCommand` block (the command had landed). Never the reason text (the session's notice
 * holds it), so COMMON's `reason` is not taken either.
 */
const { reason: _reason, ...COMMON_BUT_REASON } = COMMON;
const HOOK_FIELDS = {
  event: Schema.optional(HookEvent),
  hookId: Schema.optional(Schema.String.check(Schema.isPattern(/^(?:[a-z0-9][a-z0-9-]{0,63}(?:\.unreadable|\.late)?|\.manifest)$/))),
  layer: Schema.optional(HookLayer),
  /** A plugin handler's plugin (`layer: plugin`; `hookId` is its handler, 7F Task 10). */
  pluginId: Schema.optional(PluginIdWord),
  session: Schema.optional(Id),
  after: Schema.optional(Schema.Literal(true)),
};

/** `workspace.gc {projectId, count, bytes, skipped}` (7G Task 11): counts only, never a path. */
const WORKSPACE_FIELDS = { bytes: Schema.optional(Schema.Int), skipped: Schema.optional(Schema.Int), folders: Schema.optional(Schema.Int) };

const REVIEW_KINDS_AUDITED: ReadonlyArray<AuditKind> = ["history.drop", "review.merge", "review.policy"];
const PAIRING: ReadonlyArray<AuditKind> = ["pair.offer", "pair.redeem", "pair.approve", "pair.reject", "pair.expire"];
/** Kinds whose details may name a device or credential. */
export const AUDIT_NAME_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>([
  ...PAIRING,
  "device.revoke",
  "credential.revoke",
  "auth.fail",
]);
/** Kinds whose details may hold a remote address (owner decision 4 of 5B: pairing, revocation, failures). */
export const AUDIT_ADDRESS_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>([...PAIRING, "device.revoke", "auth.fail"]);

/** Kinds whose details name a review item, counts and branch ids (5E). */
export const AUDIT_REVIEW_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(REVIEW_KINDS_AUDITED);

/** Kinds whose details name a library by id. */
export const AUDIT_LIBRARY_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(["library.add", "library.remove", "library.set"]);

/** Kinds whose details name a linked folder by id. */
export const AUDIT_FOLDER_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(["media.folder.map"]);

const PlainDetails = Schema.Struct({ ...COMMON, ...SERVER });
const PluginDetails = Schema.Struct({ ...COMMON, ...PLUGIN_FIELDS });
/** `plugin.project.disable` (8I Task 11b): a plugin's, and `hooks: true` (its blocking hooks stop for the project). */
const PluginProjectDisableDetails = Schema.Struct({ ...COMMON, ...PLUGIN_FIELDS, hooks: Schema.optional(Schema.Literal(true)) });
/** `plugin.uiEdit` (8K Task 10): a plugin's, and `allow` (the record set, or cleared). */
const PluginUiEditDetails = Schema.Struct({ ...COMMON, ...PLUGIN_FIELDS, allow: Schema.optional(Schema.Boolean) });
const RuleDetails = Schema.Struct({ ...COMMON, ...RULE_FIELDS });
const DenialDetails = Schema.Struct({ ...COMMON, ...DENIAL_FIELDS });
const SandboxDetails = Schema.Struct({ ...COMMON, ...SANDBOX });
const HookDetails = Schema.Struct({ ...COMMON_BUT_REASON, ...HOOK_FIELDS });
const LibraryDetails = Schema.Struct({ ...COMMON, ...LIBRARY });
const FolderDetails = Schema.Struct({ ...COMMON, ...FOLDER });
const IngestDetails = Schema.Struct({ ...COMMON, ...INGEST });
const ReviewDetails = Schema.Struct({ ...COMMON, ...REVIEW_FIELDS });
const WorkspaceDetails = Schema.Struct({ ...COMMON, ...WORKSPACE_FIELDS });
const CustomiseDetails = Schema.Struct({ ...COMMON, ...CUSTOMISE_FIELDS });
const NamedDetails = Schema.Struct({ ...COMMON, ...SERVER, ...NAMES });
const AddressedDetails = Schema.Struct({ ...COMMON, ...SERVER, ...NAMES, ...ADDRESS });
type DetailsSchema = typeof PluginUiEditDetails | typeof CustomiseDetails | typeof IngestDetails | typeof WorkspaceDetails | typeof PlainDetails | typeof LibraryDetails | typeof FolderDetails | typeof NamedDetails | typeof AddressedDetails | typeof PluginDetails | typeof RuleDetails | typeof DenialDetails | typeof SandboxDetails | typeof ReviewDetails | typeof HookDetails;

/** Kinds whose details may name a plugin, a registry and a version. */
export const AUDIT_PLUGIN_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(AUDIT_KINDS.filter((k) => k.startsWith("plugin.") || k.startsWith("registry.")));

/** Kinds whose details name an upload session (remote ingest). */
export const AUDIT_INGEST_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(AUDIT_KINDS.filter((k) => k.startsWith("ingest.")));

/** Kinds whose details name a command rule or a trusted rules file. */
export const AUDIT_RULE_KINDS: ReadonlySet<AuditKind> = new Set<AuditKind>(["agent.rule.add", "agent.rule.remove", "agent.project.trust"]);

function detailsSchema(kind: AuditKind): DetailsSchema {
  if (kind === "workspace.gc") return WorkspaceDetails;
  if (kind === "customise.set") return CustomiseDetails;
  if (AUDIT_INGEST_KINDS.has(kind)) return IngestDetails;
  if (kind === "sandbox.violation") return SandboxDetails;
  if (kind === "hook.block") return HookDetails;
  if (kind === "auth.denied") return DenialDetails;
  if (AUDIT_RULE_KINDS.has(kind)) return RuleDetails;
  if (AUDIT_REVIEW_KINDS.has(kind)) return ReviewDetails;
  if (kind === "plugin.project.disable") return PluginProjectDisableDetails;
  if (kind === "plugin.uiEdit") return PluginUiEditDetails;
  if (AUDIT_PLUGIN_KINDS.has(kind)) return PluginDetails;
  if (AUDIT_ADDRESS_KINDS.has(kind)) return AddressedDetails;
  if (AUDIT_LIBRARY_KINDS.has(kind)) return LibraryDetails;
  if (AUDIT_FOLDER_KINDS.has(kind)) return FolderDetails;
  return AUDIT_NAME_KINDS.has(kind) ? NamedDetails : PlainDetails;
}

/** Each kind's closed `details` schema. */
export const AUDIT_DETAILS: { readonly [K in AuditKind]: DetailsSchema } = Object.fromEntries(
  AUDIT_KINDS.map((k) => [k, detailsSchema(k)]),
) as { readonly [K in AuditKind]: DetailsSchema };

const DECODE = {
  workspace: Schema.decodeUnknownExit(WorkspaceDetails),
  customise: Schema.decodeUnknownExit(CustomiseDetails),
  ingest: Schema.decodeUnknownExit(IngestDetails),
  sandbox: Schema.decodeUnknownExit(SandboxDetails),
  hook: Schema.decodeUnknownExit(HookDetails),
  rule: Schema.decodeUnknownExit(RuleDetails),
  denial: Schema.decodeUnknownExit(DenialDetails),
  plugin: Schema.decodeUnknownExit(PluginDetails),
  plain: Schema.decodeUnknownExit(PlainDetails),
  library: Schema.decodeUnknownExit(LibraryDetails),
  folder: Schema.decodeUnknownExit(FolderDetails),
  review: Schema.decodeUnknownExit(ReviewDetails),
  named: Schema.decodeUnknownExit(NamedDetails),
  pluginProject: Schema.decodeUnknownExit(PluginProjectDisableDetails),
  pluginUiEdit: Schema.decodeUnknownExit(PluginUiEditDetails),
  addressed: Schema.decodeUnknownExit(AddressedDetails),
};

/** True when `details` fits `kind`'s schema exactly (no other field). */
export function auditDetailsValid(kind: AuditKind, details: unknown): boolean {
  const decode = kind === "workspace.gc"
    ? DECODE.workspace
    : kind === "customise.set"
    ? DECODE.customise
    : AUDIT_INGEST_KINDS.has(kind)
    ? DECODE.ingest
    : kind === "sandbox.violation"
    ? DECODE.sandbox
    : kind === "hook.block"
    ? DECODE.hook
    : kind === "auth.denied"
    ? DECODE.denial
    : AUDIT_RULE_KINDS.has(kind)
    ? DECODE.rule
    : AUDIT_REVIEW_KINDS.has(kind)
    ? DECODE.review
    : kind === "plugin.project.disable"
    ? DECODE.pluginProject
    : kind === "plugin.uiEdit"
    ? DECODE.pluginUiEdit
    : AUDIT_PLUGIN_KINDS.has(kind)
      ? DECODE.plugin
      : AUDIT_ADDRESS_KINDS.has(kind)
        ? DECODE.addressed
        : AUDIT_LIBRARY_KINDS.has(kind)
          ? DECODE.library
          : AUDIT_FOLDER_KINDS.has(kind)
          ? DECODE.folder
          : AUDIT_NAME_KINDS.has(kind)
            ? DECODE.named
            : DECODE.plain;
  return decode(details, { onExcessProperty: "error" })._tag === "Success";
}
