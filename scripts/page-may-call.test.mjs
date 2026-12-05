// The page's `mayCall` (packages/contracts/src/page/may-call.ts) against the server's
// (src/scope-checks.ts): one table over every RPC's rule, the payloads and facts that change what
// a rule needs, and principals of every kind holding each set of scopes that changes an answer.
// The server's is the authority; the page's reads generated data and must say the same.
// The two read different things: the server a decoded payload, the page the one it is about to
// send. One payload serves both here, which is sound only where the members a rule reads are the
// same on both sides: a row holds that for every member a rule's functions read, recorded as they run.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { typeOf } from "../packages/contracts/scripts/page/emit-type.mjs";
import { FEATURE_RPCS } from "../packages/contracts/src/generated/rpc-index.ts";
import { mayCall as serverMayCall, requiredScopes as serverRequired } from "../packages/contracts/src/scope-checks.ts";
import { RPC_SCOPES } from "../packages/contracts/src/scopes.ts";
import { STREAM_RPCS } from "../packages/contracts/src/stream-rpcs.ts";
import { mayCall, PRINCIPAL_KINDS, requiredScopes, RPC_RULES, SCOPES, STREAM_TAGS } from "../packages/contracts/src/page/index.ts";

// effect is the contracts' dependency, not the root's.
const { Schema, SchemaAST } = createRequire(new URL("../packages/contracts/package.json", import.meta.url))("effect");

const TAGS = Object.keys(RPC_SCOPES);
const call = (payload = {}, facts = {}) => ({ payload, facts });

/**
 * For each rule that reads its payload or the resolved facts: calls that make it answer
 * differently. A payload here is the same on the wire and decoded (the members read are plain).
 */
const CASES = {
  "agent.session.start": [call({ mode: "plan" }), call({ mode: "edit" })],
  "analysis.status": [call({ projectId: "p" }), call()],
  "customise.get": [call({ projectId: "p" }), call()],
  "customise.names": [call({ projectId: "p" }), call()],
  "diagnostics.export": [call({ content: true }), call({ content: false })],
  "diagnostics.project": [call({ collect: "default" }), call({ collect: "off" })],
  "diagnostics.consent": [call({ purpose: "training", value: "on" }), call({ purpose: "training", value: "off" }), call({ purpose: "crash", value: "on" })],
  "jobs.submit": [call({}, { kindScopes: ["project.write", "library.admin"] }), call()],
  "jobs.cancel": [call({}, { job: "other" }), call({}, { job: "own" })],
  "jobs.pause": [call({ all: true }), call({}, { job: "other" }), call({}, { job: "own" })],
  "jobs.resume": [call({ all: true }), call({}, { job: "other" }), call({}, { job: "own" })],
  "library.set": [...["hydrate", "bandwidthMiBs", "acceptVolume", "acceptUnmounted", "acceptEmptyRoot", "aliases"].map((field) => call({ [field]: 1 })), call({ name: "n" })],
  "library.lookup": [call({ hashCandidates: true }), call()],
  "media.look": [call({ out: "frames" }), call()],
  "media.render": [call({ out: "a.mp4" }), call({ overwrite: true }), call()],
  "asset.reprobe": [call({ deep: true }), call()],
  "plugin.file.run": [call({}, { commandWrites: true }), call({ out: "a.srt" }), call()],
  "plugin.plan": [call({ allowDowngrade: true }), call()],
  "plugin.command.run": [call({}, { commandWrites: true }), call()],
  "presence.update": [call({ state: { drag: { branch: "main", ops: [] } } }), call({ state: {} }), call()],
  "project.open": [call({}, { attached: true }), call({ relocate: true }, { attached: true }), call({ relocate: true }), call()],
  "tx.commit": [call({ dryRun: true }), call({ dryRun: false }), call()],
  "project.takeover": [call({ confirm: true }), call()],
  "history.drop": [call({}, { protectedTarget: true }), call()],
};
/** Rules whose function reads neither payload nor facts: one answer. */
const CONSTANT = ["workspace.gc"];
/** A project the call names is not open here: every rule then needs `project.write` too. */
const REOPENS = call({}, { reopens: true });

const casesOf = (tag) => [call(), REOPENS, ...(CASES[tag] ?? [])];
const hasFunction = (tag) => typeof RPC_SCOPES[tag].escalate === "function" || typeof RPC_SCOPES[tag].deviceOnly === "function";
const serverRule = (tag, { payload, facts }) => `${serverRequired(tag, payload, facts).join(" ")} deviceOnly=${RPC_SCOPES[tag].deviceOnly?.(payload) === true}`;

/** The scope sets that can change an answer for a call needing `required`: all of them, each one short, none, and every scope there is. */
const scopeSets = (required) => [required, ...required.map((_, i) => required.filter((__, j) => j !== i)), [], SCOPES];
/** Every kind the contract names and one it does not, as a person and not. */
const KINDS = [...PRINCIPAL_KINDS, "aNewerKind"];

test("the page's rules are the server's: the same RPCs, the same streams", () => {
  assert.deepEqual(Object.keys(RPC_RULES), TAGS);
  assert.deepEqual([...STREAM_TAGS], [...STREAM_RPCS]);
});

test("every rule that reads its payload or the facts has calls here that change its answer", () => {
  const reading = TAGS.filter(hasFunction);
  assert.deepEqual(Object.keys(CASES).sort(), reading.filter((tag) => !CONSTANT.includes(tag)).sort());
  const unmoved = Object.keys(CASES).filter((tag) => new Set(CASES[tag].map((c) => serverRule(tag, c))).size < 2);
  assert.deepEqual(unmoved, []);
  // A constant rule is constant: its function takes no argument.
  assert.deepEqual(CONSTANT.map((tag) => [tag, RPC_SCOPES[tag].escalate.length]), CONSTANT.map((tag) => [tag, 0]));
});

/** Each member of `tag`'s payload by name, on one side of its schema (`SchemaAST.toEncoded`: the wire; `toType`: decoded): whether it may be missing, and its type. */
function payloadMembers(tag, side) {
  const schema = FEATURE_RPCS.find((rpc) => rpc._tag === tag).payloadSchema.ast;
  // A struct that refuses other keys (strictStruct) reads any value unchanged, so its encoded side is `Any`: the wire carries the struct, each member on its own side.
  const ast = side(schema)._tag === "Any" && schema._tag === "Objects" ? { _tag: "Objects", propertySignatures: schema.propertySignatures.map(({ name, type }) => ({ name, type: side(type) })) } : side(schema);
  assert.equal(ast._tag, "Objects", `${tag}'s payload is an object`);
  return new Map(ast.propertySignatures.map(({ name, type }) => [name, `${type.context?.isOptional ? "?" : ""}: ${typeOf(Schema.make(type), `${tag}.${String(name)}`, { modelTypes: { has: () => true } })}`]));
}

/** The payload members `tag`'s rule functions read over its calls: each call's payload is given through a Proxy that records the names asked for. */
function membersRead(tag) {
  const read = new Set();
  const note = (key) => typeof key === "string" && read.add(key);
  const recording = (payload) => new Proxy(payload, { get: (target, key) => (note(key), target[key]), has: (target, key) => (note(key), key in target) });
  for (const { payload, facts } of casesOf(tag)) {
    RPC_SCOPES[tag].escalate?.(recording(payload), facts);
    RPC_SCOPES[tag].deviceOnly?.(recording(payload));
  }
  return [...read];
}

test("each payload member a rule reads is the same on the wire and decoded, type and whether it may be missing, so the page's rule reads what the server's does", () => {
  const differ = [];
  const read = Object.fromEntries(TAGS.filter(hasFunction).map((tag) => [tag, membersRead(tag)]));
  for (const [tag, keys] of Object.entries(read)) {
    const [wire, decoded] = [payloadMembers(tag, SchemaAST.toEncoded), payloadMembers(tag, SchemaAST.toType)];
    for (const key of keys) if (wire.get(key) === undefined || wire.get(key) !== decoded.get(key)) differ.push(`${tag}.${key}${wire.get(key)} on the wire, ${decoded.get(key)} decoded`);
  }
  assert.deepEqual(differ, []);
  // The recording sees the reads: a rule known to read one member, one known to read several, one that reads only facts.
  assert.deepEqual([read["asset.reprobe"], read["diagnostics.consent"], read["jobs.cancel"]], [["deep"], ["purpose", "value"], []]);
});

test("the page's requiredScopes is the server's for every rule and call", () => {
  const differ = [];
  for (const tag of TAGS) {
    for (const c of casesOf(tag)) {
      const [page, server] = [requiredScopes(tag, c.payload, c.facts), serverRequired(tag, c.payload, c.facts)];
      if (page.join(" ") !== server.join(" ")) differ.push({ tag, ...c, page, server });
    }
  }
  assert.deepEqual(differ, []);
});

test("the page's mayCall is the server's for every rule, call, kind and scope set that changes an answer", () => {
  const differ = [];
  const answers = { true: 0, false: 0 };
  for (const tag of TAGS) {
    for (const c of casesOf(tag)) {
      for (const scopes of scopeSets(serverRequired(tag, c.payload, c.facts))) {
        for (const kind of KINDS) {
          for (const human of [true, false]) {
            const principal = { kind, human, scopes };
            const server = serverMayCall(principal, tag, c.payload, c.facts);
            answers[server] += 1;
            if (mayCall(principal, tag, c.payload, c.facts) !== server) differ.push({ tag, ...c, principal, server });
          }
        }
      }
    }
  }
  assert.deepEqual(differ.slice(0, 5), []);
  // The table is not one-sided: both answers occur, thousands of times each.
  assert.ok(answers.true > 2000 && answers.false > 2000, JSON.stringify(answers));
});

test("with no payload and no facts the page answers as the server does with none", () => {
  const differ = [];
  for (const tag of TAGS) {
    for (const kind of KINDS) {
      const principal = { kind, human: true, scopes: SCOPES };
      if (mayCall(principal, tag) !== serverMayCall(principal, tag)) differ.push({ tag, kind });
    }
  }
  assert.deepEqual(differ, []);
});
