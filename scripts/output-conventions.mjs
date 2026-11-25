// The output conventions (#571, owner 2026-11-24; scope decided 2026-11-25; agent spec §11.2):
// every output `fin` declares (`packages/contracts/fin-outputs.json`), every RPC result and every
// stream element (`packages/contracts/src/output-conventions.test.ts`, which checks the three
// together: one key-type map across them) keeps five rules. Each finding names the output and
// the key:
//
// - OUTPUT_TIMESTAMP: a timestamp is integer milliseconds since the epoch under a key ending in
//   `At` (or a bare `at`); an object there is a timeline position (a `Rational`). In fin's own
//   outputs it is a `UnixMs` (`format: "unix-ms"`), which also refuses a value in seconds when a
//   test runs the command; a `UnixMs` under any other key, or a key naming another unit
//   (`retryAtMs`), fails too.
// - OUTPUT_WARNING: a warning is `{code, message, details?, fix?}` (the error document's
//   shape), always in a list named `warnings`; a key named `warning` fails.
// - OUTPUT_UNION_TAG: a union of objects has a tag, a key every branch requires with string
//   literals no other branch has (one literal or a set of them per branch; D39 readers tell an
//   unknown member by it; a boolean cannot grow a third value). One branch may take any other
//   string there: D39's open last member (`otherTyped`).
// - OUTPUT_KEY_TYPE: a key has one JSON type across all outputs (integer and number are one;
//   `null` aside; a map's keys are data, not keys). An untyped value (`{}`, `Value`, or a union
//   with such a branch) under a key that has a type elsewhere is a finding too: it hides the
//   second type.
// - OUTPUT_UNTYPED: a value that says nothing of its type (`{}`, `true`, `Value`, `allOf` of
//   such, or a union with such a branch) is a finding wherever it stands, except under a
//   genuinely open key in its own object (`OPEN_OBJECT_KEYS`); type it.
// - OUTPUT_SESSION_KEY: a session id is `session` (another's `<role>Session`), never `child`,
//   `childId` or `sessionId`.
// - OUTPUT_OPEN_OBJECT: an object that names none of its keys (`{type: object}`, contracts'
//   `anyObject`, fin's `registry_output::Object`, a map of untyped values) stands only under a
//   key whose value is genuinely open (`OPEN_OBJECT_KEYS`: an error's `details`, a job's
//   `params` and `result`, …, each only in the object it belongs to, told by sibling keys);
//   under any other key it hides its shape, so type it. `allOf: [{type: object}]`, a map with
//   untyped values and no `type`, and untyped `patternProperties` are open objects too. It
//   judges the outputs `openObjects` names (every output since #740, agent spec §11.2).
// - A list's element or a map's value (#740; in the outputs `elements` names) is judged under
//   the key holding it: untyped is OUTPUT_UNTYPED, an object naming none of its keys
//   OUTPUT_OPEN_OBJECT (path `<key>[]` or `<key>{}`), unless the key is genuinely open; a list
//   without `items` has untyped elements. An object
//   with properties that admits other keys is a tolerant record, not a map: its other values are
//   not judged.
//
// Without a `type`, an empty `properties` or untyped `items` says nothing (`{properties: {}}` is
// untyped, #740).
//
// Every property is walked: objects, `anyOf`/`oneOf`/`allOf`, lists, tuples (`prefixItems`, an
// `items` list), maps (`additionalProperties`, `patternProperties`).
//
// `exceptions` ([{rule, key, at, reason}]) lists what may still break a rule, each for the
// places it names: `at` holds `"<id> <path>"` entries (the output id: a `fin` command id,
// `rpc:<method>` or `stream:<method>`; the path as findings print it), so neither a new output
// nor a new place in an excepted one can use it (#740: an `at` naming a whole output is
// OUTPUT_EXCEPTION_SCOPE). It only shrinks (`exceptionsAdded`, checked against the merge base by
// `check-registry.mjs`). An `at` entry whose output is checked but has no such finding is stale
// and fails (OUTPUT_EXCEPTION_STALE), as does an exception without `at`
// (OUTPUT_EXCEPTION_SCOPE), so the list cannot outlive its fixes; an entry for an output not in
// this run is judged only when the run holds every output (`complete`: the contracts test),
// where it is stale too.

const TIMESTAMP_KEY = /^(at|[a-z][A-Za-z0-9]*At)$/;
const UNIT_SUFFIX = /At(Ms|S|Secs|Seconds|Us|Ns)$/;
const SESSION_KEY = /^(child|childId|childSession|childSessionId|sessionId|[a-z][A-Za-z0-9]*SessionId)$/;
const WARNING_KEYS = new Set(["code", "message", "details", "fix"]);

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
  // `writes`).
  ["inputSchema", [["synopsis", "summary"]]],
  ["args", [["title", "writes"]]],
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
  ["ModelInfo", "a model manager row as fin-plugin-api's model store gives it (models.list|fetch's models[])"],
  ["Op", "an op as stored (log tx.ops[], presence drag ops[])"],
  ["ParamValue", "a parameter value, untagged by design (value, params, overrides, set)"],
  ["PatchRecord", "a stored patch record"],
  ["Permission", "a plugin job's granted permission as the job row stores it (a job view's rights.grants[])"],
  ["Probe", "fin-probe's Probe as stored in the library (probe)"],
  ["Project", "the whole project model (project.create --dry-run's project), as snapshot.get's"],
  ["Shift", "a committed diff's ripple shift (diff.shifts[], log tx.shifts[])"],
  ["VideoInfo", "an asset's video stream as the model stores it (asset.reprobe's video; its display keeps its name)"],
]);

/**
 * Stored keys (#771, agent spec §11.2): a key of a stored record whose name breaks a convention
 * another output's key sets (one type per key, `session`), kept as stored because stored shapes
 * never change (the owner's #771 ruling renamed the media results only). The value is typed
 * inline and marked `"x-stored": "<Name>"` with a name listed here (the contracts' `storedKey`,
 * `agent-payloads.ts` `STORED_CLASHES`, which says where each stands); it stays outside the
 * key-type and session rules like a stored definition's members, but must say its type
 * (OUTPUT_UNTYPED otherwise). A marker naming neither list is OUTPUT_STORED_REF; a name here no
 * output marks is OUTPUT_STORED_STALE in a run of every output (`complete`).
 */
export const STORED_KEYS = new Map([
  ["NodeApprovalRule", "an approval node's `rule`, a rule's name (an object in agent.approval.answer and agent.rules.add)"],
  ["NodeBlocks", "a message node's `blocks`, its content blocks (a count in apply, batch and caption.import)"],
  ["NodeCommandArgs", "a tool call's `commands[].args`, fin's parse (a list in the parse's own `args`)"],
  ["NodeMore", "a tool call's `more`, a count (a boolean in workspace.gc, agent.session.delete and library.lookup)"],
  ["NodeNoticeBudget", "a notice's `budget`, a budget kind (an object in agent.context)"],
  ["NodePlayhead", "a user message's `clientContext.playhead`, a Rational (an object in presence.subscribe)"],
  ["NodeSandboxProfile", "a notice's `sandboxViolation.profile`, a profile's name (a number in asset.probe)"],
  ["NodeSubagentChild", "a subagent node's `child`, a session id (`session` on every answer)"],
]);

/** An `allOf` member that is only a stored key's marker (`{"x-stored": "<Name>"}`, a filter's JSON Schema). */
const keyMarker = (m) => m && typeof m === "object" && Object.keys(m).length === 1 && typeof m["x-stored"] === "string" && STORED_KEYS.has(m["x-stored"]);

/** The stored key `s` is marked as (`x-stored` on it, or a marker among its `allOf`), when `STORED_KEYS` lists it. */
function storedKeyOf(s) {
  if (typeof s["x-stored"] === "string" && STORED_KEYS.has(s["x-stored"])) return s["x-stored"];
  return (Array.isArray(s.allOf) ? s.allOf.find(keyMarker) : undefined)?.["x-stored"];
}

/** `s` without its stored-key marker: the value's own schema. */
function unmarked(s) {
  const { "x-stored": _, ...rest } = s;
  if (Array.isArray(rest.allOf)) {
    const others = rest.allOf.filter((m) => !keyMarker(m));
    if (others.length === 0) delete rest.allOf;
    else rest.allOf = others;
  }
  return rest;
}

/** Whether `key` is genuinely open in the object `s` holding it (`OPEN_OBJECT_KEYS`). */
function openIn(key, s) {
  const props = s.properties ?? {};
  return (OPEN_OBJECT_KEYS.get(key) ?? []).some((set) => set.every((k) => k in props));
}

function resolver(root) {
  const defs = root.$defs ?? root.definitions ?? {};
  return (s) => {
    let seen = 0;
    while (s && typeof s === "object" && typeof s.$ref === "string" && seen++ < 32) {
      const name = s.$ref.replace(/^#\/(\$defs|definitions)\//, "");
      if (s.$ref === "#") s = root;
      else s = defs[name];
    }
    return s;
  };
}

const branchesOf = (s) => s.anyOf ?? s.oneOf;

/** The JSON types `s` allows, `null` aside (`[]`: untyped). */
function typesOf(s, res, depth = 0) {
  s = res(s);
  if (!s || typeof s !== "object" || depth > 8) return [];
  if (s.const !== undefined) return [jsonType(s.const)];
  if (Array.isArray(s.enum)) return [...new Set(s.enum.map(jsonType))].filter((t) => t !== "null");
  if (s.type !== undefined) {
    const t = (Array.isArray(s.type) ? s.type : [s.type]).filter((x) => x !== "null");
    return [...new Set(t.map((x) => (x === "integer" ? "number" : x)))];
  }
  const br = branchesOf(s);
  if (br) return [...new Set(br.filter((b) => !nonFinite(res(b))).flatMap((b) => typesOf(b, res, depth + 1)))];
  if (s.allOf) return [...new Set(s.allOf.flatMap((b) => typesOf(b, res, depth + 1)))];
  if (s.properties) return ["object"];
  return [];
}

/** Effect's JSON Schema of a number allows `"NaN"`, `"Infinity"` and `"-Infinity"` as a string
 * branch: that is the number's own encoding, not a second type. */
const NON_FINITE = new Set(["NaN", "Infinity", "-Infinity"]);
const nonFinite = (b) => b && b.type === "string" && Array.isArray(b.enum) && b.enum.every((v) => NON_FINITE.has(v));

function jsonType(v) {
  if (v === null) return "null";
  if (Array.isArray(v)) return "array";
  return typeof v === "number" ? "number" : typeof v;
}

const SAYS = ["type", "const", "enum", "anyOf", "oneOf", "allOf", "properties", "items", "prefixItems", "additionalProperties", "patternProperties", "$ref"];

/** Whether `s` says nothing of its value (`{}`, `true`, `Value`, `allOf` of such): not `null` alone. */
function isUntyped(s, res, depth = 0) {
  s = res(s);
  if (s === true) return true;
  if (!s || typeof s !== "object" || depth > 8) return false;
  // `{not: …}` alone says what the value is not, never what it is: untyped too. Without a
  // `type`, an empty `properties` or untyped `items` says nothing either (#740).
  const says = SAYS.filter((k) => k in s && !(s.type === undefined && emptyPart(k, s, res, depth)));
  if (Array.isArray(s.allOf) && says.every((k) => k === "allOf")) return s.allOf.every((b) => isUntyped(b, res, depth + 1));
  return says.length === 0;
}

/** Whether `s[k]` says nothing: an empty `properties`, or `items` that are untyped. */
function emptyPart(k, s, res, depth) {
  if (k === "properties") return Object.keys(s.properties ?? {}).length === 0;
  if (k === "items") return !Array.isArray(s.items) && isUntyped(s.items, res, depth + 1);
  return false;
}

const saysObject = (s) => s.type === "object" || (Array.isArray(s.type) && s.type.includes("object"));

/**
 * Whether `s` is an object that names none of its keys: no properties, its values (if any)
 * untyped. A map (`additionalProperties` or `patternProperties`) with no `type` is an object
 * too, and `allOf` members merge: `allOf: [{type: object}]` names nothing either.
 */
function isOpenObject(s, res, depth = 0) {
  s = res(s);
  if (!s || typeof s !== "object" || depth > 8) return false;
  if (Object.keys(s.properties ?? {}).length > 0) return false;
  const ap = s.additionalProperties;
  const pp = Object.values(s.patternProperties ?? {});
  if (ap === false || (typeof ap === "object" && !isUntyped(ap, res)) || pp.some((b) => !isUntyped(b, res))) return false;
  const own = saysObject(s) || ap !== undefined || pp.length > 0;
  if (Array.isArray(s.allOf) && s.allOf.length > 0) {
    // every member names nothing, and one of them (or `s`) says object
    const members = s.allOf.map(res);
    if (!members.every((b) => isUntyped(b, res) || isOpenObject(b, res, depth + 1))) return false;
    return own || members.some((b) => isOpenObject(b, res, depth + 1));
  }
  if (["const", "enum", "anyOf", "oneOf", "items", "prefixItems"].some((k) => k in s)) return false;
  return own;
}

/** The non-null schemas `s` may be (one for a plain or nullable value). */
function variants(s, res) {
  s = res(s);
  const br = s && branchesOf(s);
  if (!br) return s ? [s] : [];
  return br.map(res).filter((b) => b && !(b.type === "null" || (Array.isArray(b.type) && b.type.length === 1 && b.type[0] === "null")));
}

const isObject = (s) => s && (s.type === "object" || (Array.isArray(s.type) && s.type.includes("object")) || s.properties !== undefined);
const literal = (p) => (p.const !== undefined ? p.const : Array.isArray(p.enum) && p.enum.length === 1 ? p.enum[0] : undefined);

function isUnixMs(s, res) {
  const v = variants(s, res);
  return v.length > 0 && v.every((x) => x.format === "unix-ms" && typesOf(x, res).every((t) => t === "number"));
}

/** The string literals a tag property allows (`[]`: not a literal set). */
function literals(p) {
  if (p.const !== undefined) return typeof p.const === "string" ? [p.const] : [];
  if (Array.isArray(p.enum) && p.enum.length > 0 && p.enum.every((v) => typeof v === "string")) return p.enum;
  return [];
}

/** A tag property taking any string: D39's open last member (`otherTyped`), the one allowed. */
const anyString = (p) => p.type === "string" && p.const === undefined && p.enum === undefined;

/** Whether `k` tags the branches `br`: each requires it with literals no other has, one may take any other string. */
function tags(br, k, res) {
  let open = 0;
  const seen = new Set();
  for (const b of br) {
    const p = b.properties?.[k] && res(b.properties[k]);
    if (!p || !(b.required ?? []).includes(k)) return false;
    const lits = literals(p);
    if (lits.length === 0) {
      if (!anyString(p) || ++open > 1) return false;
      continue;
    }
    for (const l of lits) {
      if (seen.has(l)) return false;
      seen.add(l);
    }
  }
  return seen.size > 0;
}

function checkUnion(s, res, where, out) {
  const br = variants(s, res);
  if (br.length < 2 || !br.some(isObject)) return;
  if (!br.every(isObject)) {
    out.push(finding("OUTPUT_UNION_TAG", where.key, where, `${where.id}: ${where.path}: a union mixes objects and other values; give it one type`));
    return;
  }
  const keys = new Set(br.flatMap((b) => Object.keys(b.properties ?? {})));
  if (![...keys].some((k) => tags(br, k, res))) {
    out.push(finding("OUTPUT_UNION_TAG", where.key, where, `${where.id}: ${where.path}: a union of ${br.length} objects has no tag (a key every branch requires, with string literals no other branch has)`));
  }
}

/** A finding at `where` (`id`, `path`); `null` for one across outputs. */
const finding = (rule, key, where, msg) => ({ rule, key, id: where?.id ?? null, path: where?.path ?? null, msg });

function checkWarnings(key, s, res, where, out) {
  if (key === "warning") {
    out.push(finding("OUTPUT_WARNING", key, where, `${where.id}: ${where.path}: a warning goes in \`warnings\`, a list of {code, message, details?, fix?}`));
    return;
  }
  const v = variants(s, res);
  const isArray = (x) => x.type === "array" || (Array.isArray(x.type) && x.type.includes("array"));
  const items = v.length === 1 && isArray(v[0]) ? variants(v[0].items ?? {}, res) : [];
  const ok =
    items.length === 1 &&
    isObject(items[0]) &&
    Object.keys(items[0].properties ?? {}).every((k) => WARNING_KEYS.has(k)) &&
    ["code", "message"].every((k) => (items[0].required ?? []).includes(k)) &&
    ["code", "message", "fix"].every((k) => {
      const p = items[0].properties?.[k];
      return p === undefined || typesOf(p, res).every((t) => t === "string");
    });
  if (!ok) out.push(finding("OUTPUT_WARNING", key, where, `${where.id}: ${where.path}: warnings are a list of {code, message, details?, fix?}`));
}

function checkTimestamp(key, s, res, where, fin, out) {
  const types = typesOf(s, res);
  const named = TIMESTAMP_KEY.test(key);
  const ms = isUnixMs(s, res);
  if (UNIT_SUFFIX.test(key)) {
    out.push(finding("OUTPUT_TIMESTAMP", key, where, `${where.id}: ${where.path}: a timestamp's key ends in \`At\`; its unit is always milliseconds`));
  } else if (ms && !named) {
    out.push(finding("OUTPUT_TIMESTAMP", key, where, `${where.id}: ${where.path}: a timestamp's key ends in \`At\``));
  } else if (named && types.every((t) => t === "object")) {
    // a timeline position (a `Rational`), not a wall-clock time
  } else if (named && key !== "at" && !types.every((t) => t === "number")) {
    out.push(finding("OUTPUT_TIMESTAMP", key, where, `${where.id}: ${where.path}: a key ending in \`At\` is a timestamp, integer milliseconds since the epoch`));
  } else if (named && types.length > 0 && types.every((t) => t === "number")) {
    // Outside fin's own outputs a schema cannot say the unit; fin's `UnixMs` checks every value
    // it relays, so a number passes here.
    if (fin && !ms) {
      out.push(finding("OUTPUT_TIMESTAMP", key, where, `${where.id}: ${where.path}: a timestamp is integer milliseconds since the epoch${fin ? " (`UnixMs`, format unix-ms)" : ""}`));
    }
  }
}

const isNullType = (b) => b && (b.type === "null" || (Array.isArray(b.type) && b.type.length === 1 && b.type[0] === "null"));
const REF = /^#\/(\$defs|definitions)\/(.+)$/;

/**
 * The schemas a stored reference `p` names, when the marker stands on `p` or on the way to them
 * (a nullable's branch, `allOf` of one, a list's items, a map's values); `null`: no marker.
 */
function storedLeaves(p) {
  let marked = false;
  const leaves = [];
  const visit = (s, depth) => {
    if (!s || typeof s !== "object" || depth > 6) return void leaves.push(s);
    // A stored key (#771): its value typed inline beside the marker.
    const key = storedKeyOf(s);
    if (key !== undefined) {
      marked = true;
      return void leaves.push({ storedKey: key, schema: unmarked(s) });
    }
    if (s["x-stored"] === true) marked = true;
    // The marker naming its definition (Effect's `stored`, whose schema cannot hold a `$ref`):
    // that definition, typed `object` or `allOf: [{x-stored: name}]` beside it.
    if (typeof s["x-stored"] === "string") {
      marked = true;
      return void leaves.push({ $ref: `#/$defs/${s["x-stored"]}` });
    }
    if (typeof s.$ref === "string") return void leaves.push(s);
    if (Array.isArray(s.allOf) && s.allOf.length === 1 && typeof s.allOf[0]?.["x-stored"] === "string" && SAYS.filter((k) => k in s).every((k) => k === "type" || k === "allOf")) return visit(s.allOf[0], depth + 1);
    const br = branchesOf(s) ?? (Array.isArray(s.allOf) && s.allOf.length === 1 ? s.allOf : undefined);
    if (br) return void br.filter((b) => !isNullType(b)).forEach((b) => visit(b, depth + 1));
    if (s.items !== undefined && !Array.isArray(s.items)) return visit(s.items, depth + 1);
    const ap = s.additionalProperties;
    if (ap && typeof ap === "object" && Object.keys(s.properties ?? {}).length === 0) return visit(ap, depth + 1);
    leaves.push(s);
  };
  visit(p, 0);
  return marked ? leaves : null;
}

/** A stored reference at `where` (#740): each leaf a `$ref` to a listed definition, typed. */
function checkStored(leaves, res, defs, where, ctx) {
  for (const leaf of leaves) {
    if (leaf?.storedKey !== undefined) {
      ctx.storedKeys.add(leaf.storedKey);
      if (isUntyped(leaf.schema, res) || isOpenObject(leaf.schema, res)) {
        ctx.out.push(finding("OUTPUT_UNTYPED", where.key, where, `${where.id}: ${where.path}: the stored key ${leaf.storedKey} says nothing of its type`));
      }
      continue;
    }
    const name = typeof leaf?.$ref === "string" ? leaf.$ref.match(REF)?.[2] : undefined;
    const def = name === undefined ? undefined : (defs[name] ?? ctx.models[name]);
    if (name === undefined && (leaf === undefined || isUntyped(leaf, res))) {
      ctx.out.push(finding("OUTPUT_UNTYPED", where.key, where, `${where.id}: ${where.path}: a stored value that says nothing of its type; reference its definition`));
    } else if (name === undefined || !STORED_DEFS.has(name)) {
      ctx.out.push(finding("OUTPUT_STORED_REF", where.key, where, `${where.id}: ${where.path}: x-stored marks only a reference to a stored definition (${[...STORED_DEFS.keys()].join(", ")}), not ${name ?? "an inline schema"}`));
    } else if (def === undefined) {
      ctx.out.push(finding("OUTPUT_STORED_REF", where.key, where, `${where.id}: ${where.path}: ${name} names no definition (the output's $defs or the model contract's)`));
    } else {
      ctx.stored.add(name);
      if (isUntyped(def, res) || isOpenObject(def, res)) {
        ctx.out.push(finding("OUTPUT_UNTYPED", where.key, where, `${where.id}: ${where.path}: the stored definition ${name} says nothing of its type`));
      }
    }
  }
}

function walk(s, res, where, ctx, seen) {
  s = res(s);
  if (!s || typeof s !== "object") return;
  if (seen.has(s)) return;
  seen.add(s);
  if (s["x-stored"] !== undefined) {
    ctx.out.push(finding("OUTPUT_STORED_REF", where.key, where, `${where.id}: ${where.path}: x-stored marks where a stored type is referenced (a property, a list's items, a map's values), not a definition or a union's member`));
  }
  checkUnion(s, res, where, ctx.out);
  for (const b of branchesOf(s) ?? []) walk(b, res, where, ctx, seen);
  for (const b of s.allOf ?? []) walk(b, res, where, ctx, seen);
  for (const [key, p] of Object.entries(s.properties ?? {})) {
    const at = { id: where.id, key, path: where.path === "(root)" ? key : `${where.path}.${key}` };
    const stored = storedLeaves(p);
    if (stored !== null) {
      // A stored type (#740): typed by its reference, its members outside the rules.
      checkStored(stored, res, ctx.defs, at, ctx);
      // A stored key keeps its stored name (#771); a stored definition's reference does not.
      if (SESSION_KEY.test(key) && !stored.every((l) => l?.storedKey !== undefined)) ctx.out.push(finding("OUTPUT_SESSION_KEY", key, at, `${at.id}: ${at.path}: a session id's key is \`session\` (another session's \`<role>Session\`)`));
      continue;
    }
    const types = typesOf(p, res);
    const loc = `${at.id} (${at.path})`;
    if (types.length > 0) {
      const byType = (ctx.keys[key] ??= {});
      for (const t of types) (byType[t] ??= []).push(loc);
    }
    // An untyped branch (`anyOf: [{type: object}, {}]`) hides a second type as much as `{}` does.
    const untyped = isUntyped(p, res) || variants(p, res).some((b) => isUntyped(b, res));
    if (untyped) (ctx.untyped[key] ??= []).push(loc);
    const open = openIn(key, s);
    if (untyped && !open) {
      ctx.out.push(finding("OUTPUT_UNTYPED", key, at, `${at.id}: ${at.path}: a value that says nothing of its type ({}, true, \`Value\`); type it`));
    }
    checkTimestamp(key, p, res, at, ctx.fin(where.id), ctx.out);
    if (key === "warnings" || key === "warning") checkWarnings(key, p, res, at, ctx.out);
    if (ctx.openObjects(where.id) && !open && variants(p, res).some((b) => isOpenObject(b, res))) {
      ctx.out.push(finding("OUTPUT_OPEN_OBJECT", key, at, `${at.id}: ${at.path}: an object that names none of its keys; type it (only a genuinely open key, OPEN_OBJECT_KEYS, may hold any object)`));
    }
    if (SESSION_KEY.test(key)) ctx.out.push(finding("OUTPUT_SESSION_KEY", key, at, `${at.id}: ${at.path}: a session id's key is \`session\` (another session's \`<role>Session\`)`));
    walk(p, res, { ...at, open }, ctx, new Set(seen));
  }
  const list = { ...where, path: `${where.path}[]` };
  // A list with neither `items` nor `prefixItems` says nothing of its elements (Effect's
  // `Array(Unknown)`): its element is untyped (#740).
  const bare = (s.type === "array" || (Array.isArray(s.type) && s.type.includes("array"))) && s.prefixItems === undefined;
  const items = Array.isArray(s.items) ? s.items : s.items !== undefined ? [s.items] : bare ? [{}] : [];
  for (const b of [...items, ...(s.prefixItems ?? [])]) element(b, res, list, ctx, seen, true);
  const map = { ...where, path: `${where.path}{}` };
  // A map's values are judged when it is only a map: one whose values are untyped is an open
  // object, judged as its key's value above, and an object with properties that admits other
  // keys (`additionalProperties: true` or `{}`) is a tolerant record, not a map.
  const judge = Object.keys(s.properties ?? {}).length === 0 && !isOpenObject(s, res);
  const values = [s.additionalProperties, ...Object.values(s.patternProperties ?? {})].filter((b) => b && typeof b === "object");
  for (const b of values) element(b, res, map, ctx, seen, judge);
}

/**
 * A list's element or a map's value at `where` (#740): untyped (OUTPUT_UNTYPED) or an object
 * naming none of its keys (OUTPUT_OPEN_OBJECT) is a finding under the key holding the list,
 * unless that key is genuinely open (`where.open`); then walked like any value.
 */
function element(b, res, where, ctx, seen, judge) {
  if (judge && ctx.elements(where.id) && !where.open && where.key !== "") {
    const untyped = isUntyped(b, res) || variants(b, res).some((v) => isUntyped(v, res));
    if (untyped) {
      ctx.out.push(finding("OUTPUT_UNTYPED", where.key, where, `${where.id}: ${where.path}: an element that says nothing of its type ({}, true, \`Value\`); type it`));
    } else if (ctx.openObjects(where.id) && variants(b, res).some((v) => isOpenObject(v, res))) {
      ctx.out.push(finding("OUTPUT_OPEN_OBJECT", where.key, where, `${where.id}: ${where.path}: an element that names none of its keys; type it`));
    }
  }
  if (b && typeof b === "object") walk(b, res, where, ctx, seen);
}

const sample = (locs) => `${[...new Set(locs)].slice(0, 3).join(", ")}${new Set(locs).size > 3 ? ", …" : ""}`;

/**
 * The findings for `outputs` ({id: JSON Schema}), each `RULE: <id>: <path>: why` (or, for a
 * key's types, `OUTPUT_KEY_TYPE: <key> is …`). `fin`: which outputs are fin's own (a timestamp
 * is a `UnixMs`): true, false, or a function of the output id. `exceptions`: [{rule, key, at}]
 * still allowed where `at` says; an `at` entry of a checked output that matches no finding is a
 * finding, as is an exception without `at` or with an `at` naming a whole output.
 * `openObjects`: which outputs OUTPUT_OPEN_OBJECT judges (true, false, or a function of the
 * output id); `elements`: in which ones a list's element or a map's value is judged too.
 * `complete`: `outputs` holds every output there is, so an `at` naming an output not among them
 * is stale too.
 */
export function conventions(outputs, { fin = false, exceptions = [], openObjects = true, elements = true, complete = false, models = {} } = {}) {
  const fn = (v) => (typeof v === "function" ? v : () => v);
  const ctx = { out: [], keys: {}, untyped: {}, stored: new Set(), storedKeys: new Set(), models, fin: fn(fin), openObjects: fn(openObjects), elements: fn(elements) };
  for (const id of Object.keys(outputs).sort()) {
    const root = outputs[id];
    const res = resolver(root);
    ctx.defs = root.$defs ?? root.definitions ?? {};
    const where = { id, key: "", path: "(root)" };
    // A whole answer may be a stored type (`tx.commit`'s CommitAnswer).
    const stored = storedLeaves(root);
    if (stored !== null) checkStored(stored, res, ctx.defs, where, ctx);
    else walk(root, res, where, ctx, new Set());
  }
  if (complete) {
    for (const name of STORED_DEFS.keys()) {
      if (!ctx.stored.has(name)) ctx.out.push(finding("OUTPUT_STORED_STALE", name, null, `${name} is a stored definition no output references; remove it from STORED_DEFS`));
    }
    for (const name of STORED_KEYS.keys()) {
      if (!ctx.storedKeys.has(name)) ctx.out.push(finding("OUTPUT_STORED_STALE", name, null, `${name} is a stored key no output marks; remove it from STORED_KEYS`));
    }
  }
  for (const [key, byType] of Object.entries(ctx.keys)) {
    const types = Object.keys(byType);
    const where = types
      .sort((a, b) => byType[a].length - byType[b].length || a.localeCompare(b))
      .map((t) => `${t} in ${sample(byType[t])}`)
      .join("; ");
    if (types.length > 1) ctx.out.push(finding("OUTPUT_KEY_TYPE", key, null, `${key} is ${where}`));
    const untyped = ctx.untyped[key];
    if (untyped !== undefined) ctx.out.push(finding("OUTPUT_KEY_TYPE", key, null, `${key} is untyped in ${sample(untyped)}; ${where} elsewhere (type it)`));
  }
  const checked = new Set(Object.keys(outputs));
  const allows = (e, f) => e.rule === f.rule && e.key === f.key && f.id !== null && (e.at ?? []).some((a) => a === `${f.id} ${f.path}`);
  const out = ctx.out.filter((f) => !exceptions.some((e) => allows(e, f))).map((f) => `${f.rule}: ${f.msg}`);
  for (const e of exceptions) {
    if (!Array.isArray(e.at) || e.at.length === 0) {
      out.push(`OUTPUT_EXCEPTION_SCOPE: ${e.rule} ${e.key} names no output; give it \`at\`: each "<id> <path>" it holds for`);
      continue;
    }
    for (const a of e.at) {
      if (!a.includes(" ")) {
        out.push(`OUTPUT_EXCEPTION_SCOPE: ${e.rule} ${e.key} at ${a} names a whole output; pin it to one place, "<id> <path>"`);
        continue;
      }
      if (!checked.has(a.split(" ")[0])) {
        if (complete) out.push(`OUTPUT_EXCEPTION_STALE: ${e.rule} ${e.key} at ${a} names no output there is; remove it from the allow-list`);
        continue;
      }
      if (!ctx.out.some((f) => allows({ ...e, at: [a] }, f))) out.push(`OUTPUT_EXCEPTION_STALE: ${e.rule} ${e.key} at ${a} matches no finding; remove it from the allow-list`);
    }
  }
  return [...new Set(out)];
}

/**
 * The exception entries (`rule key at`) `after` lists that `before` did not (`undefined`: no
 * such file). A place (`<id> <path>`) inside an output `before` excepted whole is no addition:
 * pinning narrows an exception (#740). (#740's one-time approvals are gone with the entries they
 * let in: #771 renamed or typed every one.)
 */
export function exceptionsAdded(before, after) {
  if (before === undefined || after === undefined) return [];
  const places = (e) => (Array.isArray(e.at) && e.at.length > 0 ? e.at.map((a) => `${e.rule} ${e.key} at ${a}`) : [`${e.rule} ${e.key}`]);
  const had = new Set(JSON.parse(before).flatMap(places));
  return JSON.parse(after).flatMap((e) => places(e).filter((k) => !had.has(k) && !had.has(k.replace(/^(\S+ \S+ at \S+) .*$/, "$1"))));
}
