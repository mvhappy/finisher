// Agent rules (sub-project 7B Decisions 3-5; spec §7.2): who may run which `fin` command.
// A rule names a command glob, an effect, and optionally the conditions it applies under.
// Rules come from six layers (8J Task 4 added the server's `default`); evaluation (a `deny` anywhere wins, then `ask`, then `allow`) is
// the server's (`agent/rules.ts`); this file is only the shape, shared by the roles' data, the
// settings files and the admin RPCs.
import { Schema } from "effect";
import { Mode } from "./agent-events.ts";
import { ChallengeField } from "./auth.ts";
import { CommandRenameFields } from "./command-rename.ts";

const Count = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0));

export const RuleEffect = Schema.Literals(["allow", "ask", "deny"]);
export type RuleEffect = typeof RuleEffect.Type;

/**
 * Where a rule lives, from the one that cannot be overridden down to a role's own, then the
 * server's compiled-in `default` layer (8J Task 4), which binds every agent principal and is last
 * in the tie-break order.
 */
export const RuleLayer = Schema.Literals(["managed", "local", "project", "user", "role", "default"]);
export type RuleLayer = typeof RuleLayer.Type;

/**
 * A command glob: segments of a command name (`render`, `asset.add`), `*` inside one segment
 * and `**` across them; `plugin:@acme/*`, `rpc:*` and tool rules `tool:Bash(curl *)` are free
 * text. Matching is the server's; this bounds the text. Command, plugin and RPC names are
 * lowercase, so an uppercase letter outside a `tool:` rule (tool names are capitalised) is
 * refused: such a pattern could match nothing.
 */
export const RuleCommand = Schema.String.check(
  Schema.isMinLength(1),
  Schema.isMaxLength(200),
  Schema.isPattern(/^[A-Za-z0-9_.:@/*() -]+$/),
  Schema.isPattern(/^(?:tool:.*|[^A-Z]*)$/, { message: "a command pattern is lowercase (only a tool: rule names a capitalised tool)" }),
);

/** A root token of a portable command (#687 P1): the project's folder on whichever server reads it. */
export const PORTABLE_PROJECT = "${project}";
/** A root token of a portable command (#687 P4, #671): the requesting session's own workspace, in every session of the project. */
export const PORTABLE_WORKSPACE = "${workspace}";
/**
 * The root tokens of a linked folder and a library (#687 P5): `${folder:<id>}`, `${library:<id>}`,
 * the id a lower-case ULID (one spelling), read by each server as its own folder mapped to that id
 * (`media.folder.map`, `library.add {id}`).
 */
export const PORTABLE_ROOT_KINDS = ["folder", "library"] as const;

/**
 * The shape of a portable command (#751): `PortableCommand` without its refused segments
 * (`portableSegmentRefused`), so a `:` may stand in a segment. An entry of this shape that
 * `PortableCommand` refuses is skipped as `refusedSegment` rather than `invalid`; never a rule.
 */
export const PortableShape = Schema.String.check(
  Schema.isMinLength(1),
  Schema.isMaxLength(200),
  // Each segment named: never only dots and spaces (`.`, `..`, `. `, `...`), never ending in a dot or
  // a space (Windows drops those, and a rule's text is trimmed), none empty, no trailing `/`: an
  // entry names a path below its root, never it, above it, or another file.
  Schema.isPattern(/^tool:[A-Za-z0-9_.:@-]+\(\$\{(?:project|workspace|(?:folder|library):[0-7][0-9a-hjkmnp-tv-z]{25})\}(?:\/(?![. ]*(?:\/|\)$))[A-Za-z0-9_.:@*() -]*[A-Za-z0-9_:@*()-])+\)$/, { message: "a portable command is tool:<Tool>(<root>/<path>), the root ${project}, ${workspace}, ${folder:<id>} or ${library:<id>} (a lower-case ULID), each segment named, none only dots or spaces or ending in one" }),
);

/** A Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM0`-`9`, `LPT0`-`9`: Windows 11 reserves the `0`s too; a `$` or a superscript digit is outside the charset), in any case, alone or before spaces or an extension (#751). */
const DEVICE = /^(?:con|prn|aux|nul|com[0-9]|lpt[0-9]) *(?:\.|$)/i;

/**
 * Whether a path segment can never be portable (#717, #751): it holds a `:` (on Windows `a:b` is a
 * stream of `a` and `C:` a drive) or is a Windows device name (`NUL`, `con.txt`, `NUL .txt`: on
 * Windows a device, not a file of the project). The one check of `PortableCommand` and of the
 * server's portable names (`portable-names.ts`).
 */
export const portableSegmentRefused = (segment: string): boolean => segment.includes(":") || DEVICE.test(segment);

/** The root of a portable-shaped command (`tool:<Tool>(${workspace}/a)` → `workspace`, `${folder:<id>}` → `folder`; a tool name holds no `(`). */
export const portableRootOf = (command: string): "project" | "workspace" | "folder" | "library" => {
  const at = command.indexOf("(") + 1;
  if (command.startsWith(PORTABLE_WORKSPACE, at)) return "workspace";
  return PORTABLE_ROOT_KINDS.find((k) => command.startsWith(`\${${k}:`, at)) ?? "project";
};

/** The id a portable-shaped command's `${folder:<id>}` or `${library:<id>}` names (#687 P5); none for `${project}` and `${workspace}`. */
export const portableRootIdOf = (command: string): string | undefined => /^\$\{(?:folder|library):([0-7][0-9a-hjkmnp-tv-z]{25})\}/.exec(command.slice(command.indexOf("(") + 1))?.[1];

/** A portable-shaped command's root token (`${project}`, `${workspace}`, `${folder:<id>}`, `${library:<id>}`). */
export const portableTokenOf = (command: string): string => {
  const at = command.indexOf("(") + 1;
  return command.slice(at, command.indexOf("}", at) + 1);
};

/** The path segments of a portable-shaped command (`tool:<Tool>(${project}/a/b)` → `[a, b]`): after its root's `}/`. */
const segmentsOf = (command: string): string[] => command.slice(command.indexOf("}/", command.indexOf("(")) + 2, -1).split("/");

/**
 * A portable path rule (#687 P1), held only by `finisher.remembered.json`'s `portable` list:
 * `tool:<Tool>(${project}/<relative path>)`, `RuleCommand`'s charset plus exactly one leading
 * root token in the path argument: `${project}`, which each server reads as its own folder of the
 * project, or (P4, #671) `${workspace}`, which each server reads as the requesting session's own
 * workspace, in every session of the project, or (P5) `${folder:<id>}` / `${library:<id>}`, which each
 * server reads as its own folder mapped to that id (`portableRootOf`, `portableRootIdOf`); every path segment is named (`PortableShape`: none empty, none only dots and spaces,
 * none ending in a dot or a space, no trailing `/`) and none refused (`portableSegmentRefused`: a
 * `:`, a Windows device name), so an entry never names the project folder itself, anything above
 * it, or (on Windows) another file, a stream, a drive or a device; never with a second token. `RuleCommand`,
 * `finisher.rules.json` and `agent.rules.add` never take it.
 */
export const PortableCommand = PortableShape.check(
  Schema.makeFilter((c: string) => !segmentsOf(c).some(portableSegmentRefused) || "a portable command's path segments hold no ':' and none is a Windows device name (CON, PRN, AUX, NUL, COM0-9, LPT0-9)"),
);

const RuleWhereFields = Schema.Struct({
  /** A branch reference, resolved per project. */
  branch: Schema.optionalKey(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(200))),
  mode: Schema.optionalKey(Mode),
  /** The model preset of the session (`openrouter`, `local`). */
  preset: Schema.optionalKey(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(64))),
  bytesOver: Schema.optionalKey(Count),
  /** Micro-units of the session's currency. */
  costOver: Schema.optionalKey(Count),
  /** A render's output minutes (its range, or the whole timeline). */
  minutesOver: Schema.optionalKey(Count),
  /**
   * The permissions of the plugin the call would run (8J Task 4, plugins-first-class §6.3 M5),
   * resolved by the server: holds when that plugin's grants include one of these and its record
   * "agents may call this plugin unasked" is not set, or when the plugin cannot be resolved; never
   * for a call that runs no plugin code. The grants that can send data out only, each once.
   */
  pluginHolds: Schema.optionalKey(
    Schema.Array(Schema.Literals(["net", "secrets"]))
      .check(Schema.isMinLength(1))
      .check(Schema.makeFilter((ps: readonly string[]) => new Set(ps).size === ps.length || "pluginHolds names each permission once")),
  ),
});
const WHERE_KEYS: ReadonlySet<string> = new Set(Object.keys(RuleWhereFields.fields));

/**
 * The conditions a rule applies under; all that are present must hold (resolved values).
 * **Strict wherever it is decoded** (a rules file, a stored row, `agent.rules.add`, plan 7G
 * Task 13): a key it does not know, such as the removed `unlicensedDownload` (OD2), is refused,
 * never dropped, since dropping a condition would widen the rule to every call it names.
 */
export const RuleWhere = Schema.Record(Schema.String, Schema.Unknown)
  .check(Schema.makeFilter((w) => Object.keys(w).every((k) => WHERE_KEYS.has(k)) || `where has no condition ${JSON.stringify(Object.keys(w).find((k) => !WHERE_KEYS.has(k)))}`))
  .pipe(Schema.decodeTo(RuleWhereFields));
export type RuleWhere = typeof RuleWhere.Type;

export const Rule = Schema.Struct({
  id: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128)),
  effect: RuleEffect,
  command: RuleCommand,
  where: Schema.optionalKey(RuleWhere),
  layer: RuleLayer,
  /** Where it came from: `role:<name>`, a file path, or an approval id. */
  source: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(256)),
  /** The person who added it, when a person did. */
  createdBy: Schema.optionalKey(Schema.String),
  /** Milliseconds since the epoch. */
  createdAt: Count,
});
export type Rule = typeof Rule.Type;

// The rule RPCs (sub-project 7B Decision 7): reading them is `agent.read`; adding and removing
// `local` rules and trusting a project's file are the owner's (`agent.admin`, people only,
// with the typed code). No agent credential can write any layer.

/** Whether a project's `finisher.rules.json` applies: none, trusted, untrusted or changed since it was trusted. */
export const ProjectRulesStatus = Schema.Literals(["none", "trusted", "untrusted", "changed"]);
export type ProjectRulesStatus = typeof ProjectRulesStatus.Type;

/** The most `where` conditions a listed rule flags as `unknownWhere` (#185). */
const UNKNOWN_WHERE_MAX = 16;

/** A rule as listed: where it applies (`local` rules; its session is `session` on the wire, #571) and whether it applies now. */
export const ListedRule = Schema.Struct({
  ...Rule.fields,
  /** A rule's command, or the portable form of `finisher.remembered.json`'s `portable` list (#687). */
  command: Schema.Union([RuleCommand, PortableCommand]),
  /** Its conditions by name (an answer: the strict decode of `RuleWhere` is for what is read in). */
  where: Schema.optionalKey(RuleWhereFields),
  projectId: Schema.optionalKey(Schema.String),
  sessionId: Schema.optionalKey(Schema.String),
  /** False for a project rule while the project is untrusted or its file changed. */
  applies: Schema.Boolean,
  /** A person's `remember` wrote this allow (the server's record proves it): it lifts a matching ask of its project. */
  remembered: Schema.optionalKey(Schema.Literal(true)),
  /** A stored row standing as a deny of everything, and why (`whereInvalid`: it names a condition that is not one now, 7G Task 13). */
  refused: Schema.optionalKey(Schema.Literal("whereInvalid")),
  /**
   * Its `where` conditions this server cannot evaluate yet (#185): today `costOver`, with no per-call
   * cost estimate. Kept and failing closed: a `deny` or `ask` applies as if each held, an `allow`
   * never fires. `agent.rules.add` refuses them (`INVALID_REQUEST {field: where.costOver, reason:
   * notSupported}`). Open names, so a client still reads a later server that flags another condition.
   */
  unknownWhere: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(64))).check(Schema.isMaxLength(UNKNOWN_WHERE_MAX))),
  /**
   * A project file's rule naming one file by its host-absolute path (owner decision 2026-11-24,
   * #672): `own` when a `remember` on this server wrote it (its record proves it; `agent.rules.localize`
   * moves it to the project's `local` layer), `foreign` otherwise (another machine's, a deny, or
   * one edited by hand). Such a rule lifts nothing on another machine and leaks this one's layout.
   */
  hostPath: Schema.optionalKey(Schema.Literals(["own", "foreign"])),
  /**
   * An allow of `finisher.remembered.json` this server would adopt at the project's next trust
   * (#687 P2): another person remembered it, this server holds no record of it, no one here
   * declined it, and it names no host path or shell text. It lifts nothing until then.
   */
  adoptable: Schema.optionalKey(Schema.Literal(true)),
  /** With `remembered`: this server's record was adopted at a trust (#687 P2), not written by its own `remember`. */
  origin: Schema.optionalKey(Schema.Literal("adopt")),
  /** An adopted allow a person took back on this server (`agent rules rm <id>`): no trust adopts it again while the file holds the line. */
  declined: Schema.optionalKey(Schema.Literal(true)),
  /**
   * A `${folder:<id>}` or `${library:<id>}` line that applies to nothing here (#687 P5): its root is
   * not mapped on this server (`unmapped`), or this server's record of the allow was bound to
   * another mapping of it (`changed`: it lifts nothing until the mapping is put back or a trust adopts it again).
   */
  rootState: Schema.optionalKey(Schema.Literals(["unmapped", "changed"])),
  /** The folder a `${folder:<id>}` or `${library:<id>}` line's root is mapped to on this server (#687 P5); listed to people only. */
  rootPath: Schema.optionalKey(Schema.String),
  ...CommandRenameFields,
}).pipe(Schema.encodeKeys({ sessionId: "session" }));
export type ListedRule = typeof ListedRule.Type;

/**
 * `agent.rules.list`: the rules of every layer that apply to a project (or to one session,
 * with its role's), or every local rule and the server's when neither is named.
 */
export const AgentRulesListPayload = Schema.Struct({
  projectId: Schema.optionalKey(Schema.String),
  sessionId: Schema.optionalKey(Schema.String),
});
/** The hash a person trusts: `sha256:<hex>` of the project file's bytes, `none` for no file. */
export const RulesHash = Schema.String.check(Schema.isPattern(/^(?:sha256:[0-9a-f]{64}|none)$/));

/**
 * The project's `finisher.customise.json` as the trust screen shows it (8I Task 8, plugins-first-class
 * §4.6): its state against `project_trust.customiseHash` (`unreadable`: a link, a FIFO, past the cap,
 * or not the file's shape, with `reason`; such a file has no hash and cannot be trusted), the hash
 * `agent.project.trust`'s `expectedCustomiseHash` binds (covering the profile it names), the file as
 * written (`fileText`), the profile expanded (`namedProfile`), the plugin settings it sets, every entry that would not apply
 * (`ignored`: not project-settable, a path, an unknown key or alias kind) and, while it applies, its
 * `recommend` as suggestions labelled `projectFile` (never a plan). Listed to people only.
 */
export const ProjectCustomiseListing = Schema.Struct({
  status: Schema.Literals(["none", "untrusted", "trusted", "changed", "unreadable"]),
  customiseHash: Schema.optionalKey(RulesHash),
  reason: Schema.optionalKey(Schema.String),
  /** The file as written (its UTF-8 text). */
  fileText: Schema.optionalKey(Schema.String),
  /** The profile its `profile` key names: its content hash and definition (two-space JSON) when installed here. */
  namedProfile: Schema.optionalKey(Schema.Struct({ id: Schema.String, sha256: Schema.optionalKey(Schema.String), definitionJson: Schema.optionalKey(Schema.String) })),
  /** The plugin settings (`@pub/name:<key>`) it sets that apply, each value as JSON. */
  pluginSettings: Schema.optionalKey(Schema.Array(Schema.Struct({ key: Schema.String, valueJson: Schema.String }))),
  ignored: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        key: Schema.optionalKey(Schema.String),
        kind: Schema.optionalKey(Schema.String),
        name: Schema.optionalKey(Schema.String),
        /** The profile the entry comes from (the one the file names). */
        fromProfile: Schema.optionalKey(Schema.String),
        reason: Schema.String,
      }),
    ),
  ),
  suggestions: Schema.optionalKey(Schema.Array(Schema.Struct({ id: Schema.String, projectId: Schema.String, reason: Schema.String, from: Schema.Literal("projectFile") }))),
});
export type ProjectCustomiseListing = typeof ProjectCustomiseListing.Type;

export const AgentRulesListSuccess = Schema.Struct({
  rules: Schema.Array(ListedRule),
  /** The project's file, when a project is named (by `projectId` or the session's). */
  projectRules: Schema.optionalKey(ProjectRulesStatus),
  /** The file's hash now (what `agent.project.trust` binds); absent when it cannot be read. */
  rulesHash: Schema.optionalKey(RulesHash),
  /** Why the file does not apply as it is: deleted since trusted, unreadable, or not rules. */
  projectRulesReason: Schema.optionalKey(Schema.Literals(["deleted", "unreadable", "invalidRules"])),
  /**
   * What of the project's `finisher.remembered.json` is skipped (#678): an entry (`id`, or `#<index>`
   * when it has none) that is not an exact `allow` or `deny` (`notExact`: a glob, a bare tool name,
   * a `where`, an `ask`) or does not decode (`invalid`, a repeated id too), or the whole file (no
   * `id`: `unreadable`, a link included, `notRules`, `unknownVersion`, a newer server's, or
   * `conflicted`, holding git conflict markers, #687 Q9). Never a deny of everything. A portable
   * entry of the portable shape whose path segment is refused (`refusedSegment`, #751: a `:`, a
   * Windows device name) carries its `effect` and `command`: it applies on no server.
   */
  rememberedSkipped: Schema.optionalKey(
    Schema.Array(
      Schema.Union([
        Schema.Struct({ id: Schema.optionalKey(Schema.String), reason: Schema.Literals(["unreadable", "notRules", "unknownVersion", "conflicted", "invalid", "notExact"]) }),
        Schema.Struct({ id: Schema.String, reason: Schema.Literal("refusedSegment"), effect: Schema.Literals(["allow", "deny"]), command: PortableShape }),
      ]),
    ),
  ),
  /**
   * `finisher.remembered.json`'s hash, of the bytes listed (`none`: no file; absent when it cannot
   * be read, a link included), what `agent.project.trust`'s `expectedRememberedHash` binds (#687 P2).
   */
  rememberedHash: Schema.optionalKey(RulesHash),
  /**
   * The mappings here of the roots `finisher.remembered.json`'s `${folder:<id>}` and
   * `${library:<id>}` allows name (#687 P5; `none`: no such line), what `agent.project.trust`'s
   * `expectedRootsHash` binds.
   */
  rootsHash: Schema.optionalKey(RulesHash),
  /** The project's `finisher.customise.json` (8I Task 8), to a person, when a project is named. */
  projectCustomise: Schema.optionalKey(ProjectCustomiseListing),
});

/** `agent.rules.add`: a `local` rule for every agent call, one project's or one session's. */
export const AgentRulesAddPayload = Schema.Struct({
  effect: RuleEffect,
  command: RuleCommand,
  where: Schema.optionalKey(RuleWhere),
  projectId: Schema.optionalKey(Schema.String),
  sessionId: Schema.optionalKey(Schema.String),
  challenge: ChallengeField,
});
export const AgentRulesAddSuccess = Schema.Struct({ rule: ListedRule });

/**
 * `agent.rules.remove`: a `local` rule by id, or a rule of a project's `finisher.remembered.json`
 * (#678 review): this server's remembered allow found by its record, any rule there with
 * `projectId`; taken out of the file with its record (`removed: false` when there is none). An
 * allow adopted at trust (#687 P2) named without `projectId` is declined on this server instead:
 * its record goes, the file is left for everyone else (`declined`).
 */
export const AgentRulesRemovePayload = Schema.Struct({ id: Schema.String, projectId: Schema.optionalKey(Schema.String), challenge: ChallengeField });
/**
 * `forgotten`: the remembered file could not be read whole, so it was left alone and only this
 * server's record of the rule forgotten (#678 review). `declined`: an adopted allow no longer lifts
 * on this server and is not adopted again; the line stays in the file (#687 P2).
 */
export const AgentRulesRemoveSuccess = Schema.Struct({ removed: Schema.Boolean, forgotten: Schema.optionalKey(Schema.Literal(true)), declined: Schema.optionalKey(Schema.Literal(true)) });

/**
 * `agent.rules.localize` (`finisherd agent rules localize <dir|id> [--dry-run]`; #672): moves the
 * project file's `own` host-path rules to the project's `local` layer, with their proof, and its
 * other `own` remembered allows to `finisher.remembered.json` (`relocated`, #678), in one rewrite of
 * `finisher.rules.json`, when the file applies here (trusted as it is now); a trust of the file as
 * it was moves to the new hash. Own rules of a file that does not apply, and `foreign` ones, are
 * only reported. `dryRun` changes nothing (and needs no code). `expectedHash`: the `rulesHash` the
 * person was shown (a dry run's); a file changed since is `INVALID_REQUEST {field: expectedHash,
 * reason: changed}`, as `agent.project.trust`.
 */
export const AgentRulesLocalizePayload = Schema.Struct({
  projectId: Schema.String,
  dryRun: Schema.optionalKey(Schema.Boolean),
  expectedHash: Schema.optionalKey(RulesHash),
  /** `finisher.remembered.json`'s hash as shown (the dry run's `rememberedHash`, #678 review); changed since is refused the same way. */
  expectedRememberedHash: Schema.optionalKey(RulesHash),
  challenge: ChallengeField,
});
export const AgentRulesLocalizeSuccess = Schema.Struct({
  /** The file's rules moved (or that a dry run would move), as the file held them. */
  moved: Schema.Array(ListedRule),
  /** Own rules left in a file that does not apply here: trust the project first, then localize. */
  untrusted: Schema.Array(ListedRule),
  /** The file's host-path rules left where they are. */
  foreign: Schema.Array(ListedRule),
  /** The file's other remembered allows of this server moved to `finisher.remembered.json` (or that a dry run would move), as the file held them. */
  relocated: Schema.Array(ListedRule),
  /** Remembered allows not relocated: `finisher.remembered.json` holds their id with another rule (#678 review). */
  conflicted: Schema.optionalKey(Schema.Array(ListedRule)),
  /** The file's hash afterwards (`none`: no file). */
  rulesHash: RulesHash,
  /** `finisher.remembered.json`'s hash afterwards (`none`: no file); absent from an older server. */
  rememberedHash: Schema.optionalKey(RulesHash),
  // On the wire `moved` is `movedRules` (#571: `moved` is a yes/no in `branch.seen.ack`).
}).pipe(Schema.encodeKeys({ moved: "movedRules" }));

/**
 * `agent.project.trust` (`finisherd project trust <id>`): trusts the project's
 * `finisher.rules.json` as the person saw it: `expectedHash` is the `rulesHash` listed to them,
 * and a file changed since is `INVALID_REQUEST {field: expectedHash, reason: changed}` (a later
 * change stops it applying again).
 */
/** At most this many ids in `expectedAdopt`: more than a 256 KiB remembered file can hold. */
export const EXPECTED_ADOPT_MAX = 8192;
export const AgentProjectTrustPayload = Schema.Struct({
  projectId: Schema.String,
  expectedHash: RulesHash,
  /** Also trust `prompts/*.json` as the person saw it (`agent.savedPrompt.list`'s `promptsHash`); absent: they stay untrusted. */
  expectedPromptsHash: Schema.optionalKey(RulesHash),
  /** Also trust `finisher.hooks.json` as the person saw it (`agent.hooks.list`'s `hooksHash`); absent: its hooks stay as they are. */
  expectedHooksHash: Schema.optionalKey(RulesHash),
  /**
   * Binds adoption to `finisher.remembered.json` as the person saw it (`agent.rules.list`'s
   * `rememberedHash`, #687 P2; the lines adopted are `expectedAdopt`'s): a file changed since is `INVALID_REQUEST
   * {field: expectedRememberedHash, reason: changed}` and nothing changes, the trust included.
   * Absent (an older client): nothing is adopted.
   */
  expectedRememberedHash: Schema.optionalKey(RulesHash),
  /**
   * The ids of the `adoptable` allows the person was shown (#687 P2 re-check): the trust adopts
   * only those still adoptable, never one it did not show (a listing taken before another trust can
   * be stale while both hashes hold). Absent: nothing is adopted.
   */
  expectedAdopt: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128))).check(Schema.isMaxLength(EXPECTED_ADOPT_MAX))),
  /**
   * Binds the adoption of `${folder:<id>}` and `${library:<id>}` allows to the roots' mappings as
   * listed (`agent.rules.list`'s `rootsHash`, #687 P5): mappings changed since are `INVALID_REQUEST
   * {field: expectedRootsHash, reason: changed}` and nothing changes. Absent (an older client): no root line is adopted.
   */
  expectedRootsHash: Schema.optionalKey(RulesHash),
  /**
   * Also trust `finisher.customise.json` as the person saw it (`agent.rules.list`'s
   * `projectCustomise.customiseHash`, which covers the profile it names; 8I Task 8): a file or
   * profile changed since is `INVALID_REQUEST {field: expectedCustomiseHash, reason: changed}` and
   * nothing changes. Absent: its trust stays as it was.
   */
  expectedCustomiseHash: Schema.optionalKey(RulesHash),
  challenge: ChallengeField,
});
export const AgentProjectTrustSuccess = Schema.Struct({
  projectId: Schema.String,
  rulesHash: Schema.String,
  /** How many rules the file holds. */
  rulesTotal: Count,
  /** The prompt files' combined hash, when `expectedPromptsHash` trusted them. */
  promptsHash: Schema.optionalKey(Schema.String),
  /** The hooks file's hash, when `expectedHooksHash` trusted it. */
  hooksHash: Schema.optionalKey(Schema.String),
  /** How many remembered allows the trust adopted (#687 P2; 0 without `expectedRememberedHash`); absent from an older server. */
  adoptedTotal: Schema.optionalKey(Count),
  /** `finisher.remembered.json`'s hash as read by the trust (`none`: no file); absent when it cannot be read, or from an older server. */
  rememberedHash: Schema.optionalKey(RulesHash),
  /** The project file's hash, when `expectedCustomiseHash` trusted it. */
  customiseHash: Schema.optionalKey(Schema.String),
  trustedAt: Count,
});
