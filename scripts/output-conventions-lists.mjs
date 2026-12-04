// The output conventions' lists (`scripts/output-conventions.mjs`, agent spec §11.2): the genuinely
// open keys, the stored definitions and the stored keys.

/**
 * Keys whose value is an object of any shape on purpose: what a caller, a kind or a plugin
 * puts there is its own. Each is open only in the object it belongs to, told by sibling keys
 * (the object holding it has every key of one of the sets); anywhere else it types its object
 * like every other key.
 */
export const OPEN_OBJECT_KEYS = new Map([
  // An error's or a warning's facts (`code`, `message`; spec §19), as each code has its own;
  // an audit row's (`code`, `outcome`), a merge note's or problem's (`reason`, `opIndex`,
  // `txId`), a verify check's (`name`, `ok`) and a layer a look left out (`code`, `item`,
  // `drawn`: its code's facts, #771).
  ["details", [["code", "message"], ["code", "outcome"], ["reason", "opIndex", "txId"], ["name", "ok"], ["code", "item", "drawn"]]],
  // A job kind's own params and result (each kind, a plugin's among them, has its own): the
  // job view (`kind`, `state`).
  ["params", [["kind", "state"]]],
  ["result", [["kind", "state"]]],
  // An approval card's subject (`kind`, `status`): the command and its resolved arguments,
  // or a budget's ask.
  ["subject", [["kind", "status"]]],
  // A JSON Schema document (#740): any schema, by the meta-schema. A command's input schema in
  // `fin help` (`synopsis`, `summary`) and a plugin command's argument schema (`title`,
  // `writes`), and a file command's (`title`, `direction`).
  ["inputSchema", [["synopsis", "summary"]]],
  ["args", [["title", "writes"], ["title", "direction"]]],
]);

/**
 * The stored boundary (#740, coordinator 2026-11-25; agent spec §11.2): fin-core's stored and
 * model types, whose names and shapes never change for an output's sake (#571's "stored shapes
 * never change", as `snapshot.get`'s `project`). An output references one with the marker
 * `"x-stored": true` where it names the type (on the property, a nullable's branch, or a list's
 * items or a map's values: schemars' `extend("x-stored" = true)`), or `"x-stored": "<Name>"`
 * naming the definition where the schema cannot reference it (the contracts' generated
 * `stored`: `{type: object, allOf: [{"x-stored": "<Name>"}]}`); the
 * value must be typed, by a `$ref` to one of these definitions (in the output's `$defs`, or the
 * model contract's, `models`), but its members stay outside the key-type, union-tag, timestamp
 * and other rules. The marker anywhere else, or on a ref to another definition, is
 * OUTPUT_STORED_REF; an untyped value under it OUTPUT_UNTYPED; a name here that no output
 * references is OUTPUT_STORED_STALE in a run of every output (`complete`).
 */
export const STORED_DEFS = new Map([
  ["AnyPayload", "a journal kind's payload, one schema per kind (diagnostics.export)"],
  ["AudioPlan", "fin-core's audio plan, the mixer's model (eval.audio's plan)"],
  ["Change", "a committed diff's change (diff.changes[], log tx.changes[])"],
  ["CommitAnswer", "tx.commit's answer: the CommittedTx as stored"],
  ["CommittedTx", "an op-log record as stored (tx.get, branch.create, history pages, a merge's committed)"],
  ["Conflict", "a merge conflict as control.db stores it in a review's subject (review.subject.conflicts[])"],
  ["FramePlan", "fin-core's frame plan, the renderer's model (eval.frame's plan)"],
  ["LogPos", "a record link's `{seq, hash}` as stored, format 4 (log atHead, sourceAt)"],
  ["MaskSource", "a mask list entry's kind-tagged source as the model stores it (mask.update's source, mask.ls's masks[].source)"],
  ["MaskSpec", "a mask list entry without its id, as mask.add stores it (mask.add's spec)"],
  ["ModelInfo", "a model manager row as fin-plugin-api's model store gives it (models.list|fetch's models[])"],
  ["Op", "an op as stored (log tx.ops[], presence drag ops[])"],
  ["ParamValue", "a parameter value, untagged by design (value, params, overrides, set)"],
  ["PatchRecord", "a stored patch record"],
  ["Permission", "a plugin job's granted permission as the job row stores it (a job view's rights.grants[])"],
  ["Probe", "fin-probe's Probe as stored in the library (probe)"],
  ["Project", "the whole project model (project.create --dry-run's project), as snapshot.get's"],
  ["Shift", "a committed diff's ripple shift (diff.shifts[], log tx.shifts[])"],
  ["Transcript", "a transcript artifact as the analysis cache stores it (analysis.get's transcript: a slice of its items)"],
  ["UiContributions", "a plugin manifest's contributes.ui as installed and validated by fin-plugin-api (plugin.ui.contributions's plugins[].ui, less what was skipped)"],
  ["VideoInfo", "an asset's video stream as the model stores it (asset.reprobe's video; its display keeps its name)"],
]);

/**
 * Stored keys (#771, agent spec §11.2): a key of a stored record whose name breaks a convention
 * another output's key sets (one type per key, `session`), kept as stored because stored shapes
 * never change (the owner's #771 ruling renamed the media results only). The value is typed
 * inline and marked `"x-stored": "<Name>"` with a name listed here (the contracts' `storedKey`,
 * `agent-payloads.ts` `STORED_CLASHES`, which says where each stands); it stays outside the
 * key-type and session rules like a stored definition's members, but must say its type
 * (OUTPUT_UNTYPED otherwise). Each name is tied to its key and the places it stands (`at`,
 * `"<id> <path>"` as findings print them): a marker naming neither list, or a listed name on
 * another key or at another place, is OUTPUT_STORED_REF; a name here no output marks is
 * OUTPUT_STORED_STALE in a run of every output (`complete`).
 */
export const STORED_KEYS = new Map([
  ["NodeApprovalRule", { key: "rule", at: ["stream:agent.watch nodeInfo.payload.rule"], why: "an approval node's `rule`, a rule's name (an object in agent.approval.answer and agent.rules.add)" }],
  ["NodeBlocks", { key: "blocks", at: ["stream:agent.watch nodeInfo.payload.blocks"], why: "a message node's `blocks`, its content blocks (a count in apply, batch and caption.import)" }],
  ["NodeCommandArgs", { key: "args", at: ["stream:agent.watch nodeInfo.payload.commands[].args"], why: "a tool call's `commands[].args`, fin's parse (a list in the parse's own `args`)" }],
  ["NodeMore", { key: "more", at: ["stream:agent.watch nodeInfo.payload.more"], why: "a tool call's `more`, a count (a boolean in workspace.gc, agent.session.delete and library.lookup)" }],
  ["NodeNoticeBudget", { key: "budget", at: ["stream:agent.watch nodeInfo.payload.budget"], why: "a notice's `budget`, a budget kind (an object in agent.context)" }],
  ["NodePlayhead", { key: "playhead", at: ["stream:agent.watch nodeInfo.payload.clientContext.playhead"], why: "a user message's `clientContext.playhead`, a Rational (an object in presence.subscribe)" }],
  ["NodeSandboxProfile", { key: "profile", at: ["stream:agent.watch nodeInfo.payload.sandboxViolation.profile"], why: "a notice's `sandboxViolation.profile`, a profile's name (a number in asset.probe)" }],
  ["NodeSubagentChild", { key: "child", at: ["stream:agent.watch nodeInfo.payload.child"], why: "a subagent node's `child`, a session id (`session` on every answer)" }],
]);
