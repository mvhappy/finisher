import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  checkKernelSteps,
  checkStepArgs,
  checkStepOutputs,
  extractKernelSteps,
  extractStepArgs,
  extractStepNames,
  extractStepOutputs,
  files,
  loadRpcResultSchemas,
  outputs,
  render,
  schemaPointerIsString,
} from "./workflow-steps.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

test("extractKernelSteps parses sorted allow-list and fails on malformed entries", () => {
  const good = `
pub const KERNEL_STEPS: &[&str] = &[
    // comment
    "asset.hash",
    "branch.new",
];
`;
  assert.deepEqual(extractKernelSteps(good), ["asset.hash", "branch.new"]);

  for (const bad of [
    `pub const KERNEL_STEPS: &[&str] = &[ "bad_name" ];`,
    `pub const KERNEL_STEPS: &[&str] = &[ not_a_string ];`,
  ]) {
    assert.throws(() => extractKernelSteps(bad), /cannot parse/i);
  }
});

test("extractStepOutputs and extractStepNames parse declared kernel steps from KERNEL_STEP_OUTPUTS", () => {
  const sample = `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    (
        "branch.new",
        &[KernelStepOutput { name: "branch", kind: OutputIdKind::Branch, pointer: "/branchInfo/id" }],
    ),
    (
        "asset.hash",
        &[
            KernelStepOutput { name: "asset", kind: OutputIdKind::Asset, pointer: "/asset" },
            KernelStepOutput { name: "job", kind: OutputIdKind::Job, pointer: "/job" },
        ],
    ),
];
`;
  assert.deepEqual(extractStepNames(sample), ["branch.new", "asset.hash"]);
  assert.deepEqual(extractStepOutputs(sample), [
    {
      command: "branch.new",
      outputs: [{ name: "branch", kind: "Branch", pointer: "/branchInfo/id" }],
    },
    {
      command: "asset.hash",
      outputs: [
        { name: "asset", kind: "Asset", pointer: "/asset" },
        { name: "job", kind: "Job", pointer: "/job" },
      ],
    },
  ]);
});

test("extractStepNames fails on any unparseable tuple instead of silently dropping it", () => {
  const badSamples = [
    `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    ("branch.new", &[KernelStepOutput { name: "branch", kind: OutputIdKind::Branch, pointer: "/branchInfo/id" }]),
    ("unknown_command", &[KernelStepOutput { name: "x", kind: OutputIdKind::Job, pointer: "/x" }]),
];
`,
    `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    ("branch.new", &[("branch", OutputIdKind::Branch)]),
];
`,
    `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    ("branch.new", &[]),
];
`,
    `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    not_a_tuple,
];
`,
  ];
  for (const sample of badSamples) {
    assert.throws(() => extractStepNames(sample), /cannot parse|invalid|empty/i);
  }
});

test("checkKernelSteps accepts single-RPC server rows and refuses multi-RPC, path, file, composable, dynamic, client-only, and unknown commands", () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));

  assert.deepEqual(checkKernelSteps(["asset.hash", "branch.new", "checkpoint", "project.status"], reg), [
    { command: "asset.hash", rpc: "asset.hash" },
    { command: "branch.new", rpc: "branch.create" },
    { command: "checkpoint", rpc: "history.checkpoint" },
    { command: "project.status", rpc: "project.status" },
  ]);

  assert.throws(() => checkKernelSteps(["branch.new", "asset.hash"], reg), /must be sorted/i);
  assert.throws(() => checkKernelSteps(["branch.new", "branch.new"], reg), /duplicate/i);

  for (const [cmd, re] of [
    ["asset.add", /path argument/i],
    ["render", /path argument/i],
    ["look", /path argument/i],
    ["project.create", /path argument/i],
    ["view", /client-only|no server RPC/i],
    ["help", /client-only|no server RPC/i],
    ["plugin.file", /file command/i],
    ["plugin.files", /file command/i],
    ["plugin:<id>/<command>", /dynamic/i],
    ["clip.insert", /composable|tx\.commit/i],
    ["batch", /tx\.commit builder/i],
    ["analysis.run", /single RPC/i],
    ["asset.reprobe", /single RPC/i],
    ["project.acknowledge", /single RPC/i],
    ["no.such.command", /not in .*registry\.json/i],
  ]) {
    assert.throws(() => checkKernelSteps([cmd], reg), re, `expected ${cmd} to be refused`);
  }
});

test("committed KERNEL_STEPS allow-list excludes multi-RPC, client-orchestrated, file-reading, and client-local commands", () => {
  const stepsSource = readFileSync(join(REPO, "crates/fin-plugin-api/src/workflow/steps.rs"), "utf8");
  const allowed = new Set(extractKernelSteps(stepsSource));
  for (const excluded of [
    "plugin.update",
    "plugin.install",
    "diagnostics.export",
    "agent.spawn",
    "analysis.run",
    "asset.reprobe",
    "eval.audio",
    "eval.frame",
    "fonts.fetch",
    "fonts.ls",
    "library.files",
    "library.scan",
    "library.set",
    "library.show",
    "listen",
    "log",
    "media.pcm",
    "media.proxy",
    "media.thumbs",
    "media.wave",
    "note",
    "plugin.commands",
    "project.acknowledge",
    "project.rebuild",
    "project.takeover",
    "review.decide",
    "review.merge",
    "workspace.gc",
    "try",
    "try.keep",
    "try.drop",
    "status",
    "context",
    "asset.refresh",
    "batch",
    "clip.insert",
    // A client-side default that depends on the other arguments, a fixed projection, or a
    // client-side verdict on a success answer.
    "analysis.get",
    "analysis.status",
    "budget",
    "wait",
    "project.verify",
    "diagnostics.show",
  ]) {
    assert.ok(!allowed.has(excluded), `${excluded} must not be in KERNEL_STEPS`);
  }
  for (const kept of ["asset.hash", "asset.relink", "branch.new", "checkpoint", "job.show", "media.probe", "project.status"]) {
    assert.ok(allowed.has(kept), `${kept} should be in KERNEL_STEPS`);
  }
});

test("checkStepOutputs refuses outputs missing, non-allow-listed, or non-string in the RPC result schema", async () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));
  const allowList = ["asset.hash", "branch.new", "project.status"];
  const rpcSchemas = await loadRpcResultSchemas(REPO);

  assert.doesNotThrow(() =>
    checkStepOutputs(
      [
        { command: "branch.new", outputs: [{ name: "branch", kind: "Branch", pointer: "/branchInfo/id" }] },
        { command: "asset.hash", outputs: [{ name: "asset", kind: "Asset", pointer: "/asset" }] },
      ],
      allowList,
      reg,
      rpcSchemas,
    ),
  );

  // `asset.hash`'s `job` is optional (absent on an already-hashed success): refused.
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "asset.hash", outputs: [{ name: "job", kind: "Job", pointer: "/job" }] }],
        allowList,
        reg,
        rpcSchemas,
      ),
    /does not resolve to a string id field/i,
  );

  // Command not in allow-list is refused even if its RPC exists.
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "job.show", outputs: [{ name: "job", kind: "Job", pointer: "/id" }] }],
        allowList,
        reg,
        rpcSchemas,
      ),
    /not in KERNEL_STEPS/i,
  );

  // `project.status` returns `branches` (an array) and has no `/branch` field.
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "project.status", outputs: [{ name: "branch", kind: "Branch", pointer: "/branch" }] }],
        allowList,
        reg,
        rpcSchemas,
      ),
    /does not resolve to a string id field/i,
  );
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "project.status", outputs: [{ name: "branch", kind: "Branch", pointer: "/branches" }] }],
        allowList,
        reg,
        rpcSchemas,
      ),
    /does not resolve to a string id field/i,
  );
  // Root pointer `""` resolves on a bare-string result schema.
  assert.equal(schemaPointerIsString({ schema: { type: "string" } }, ""), true);
  assert.equal(schemaPointerIsString({ schema: { type: "object", properties: {} } }, ""), false);
});

test("schemaPointerIsString requires string or nullable string in every variant", () => {
  // Type array mixing string and number must be refused.
  assert.equal(
    schemaPointerIsString(
      { schema: { type: "object", properties: { id: { type: ["string", "number"] } }, required: ["id"] } },
      "/id",
    ),
    false,
  );
  // Nullable string type array is accepted; null-only is refused.
  assert.equal(
    schemaPointerIsString(
      { schema: { type: "object", properties: { id: { type: ["string", "null"] } }, required: ["id"] } },
      "/id",
    ),
    true,
  );
  assert.equal(
    schemaPointerIsString(
      { schema: { type: "object", properties: { id: { type: ["null"] } }, required: ["id"] } },
      "/id",
    ),
    false,
  );
  // Object union where one variant's /id is string and another's is number must be refused.
  assert.equal(
    schemaPointerIsString(
      {
        schema: {
          oneOf: [
            { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
            { type: "object", properties: { id: { type: "number" } }, required: ["id"] },
          ],
        },
      },
      "/id",
    ),
    false,
  );
  // Object union where one variant omits /id must be refused.
  assert.equal(
    schemaPointerIsString(
      {
        schema: {
          anyOf: [
            { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
            { type: "object", properties: { other: { type: "string" } }, required: ["other"] },
          ],
        },
      },
      "/id",
    ),
    false,
  );
  // Object union where every variant has /id as string or string|null is accepted.
  assert.equal(
    schemaPointerIsString(
      {
        schema: {
          oneOf: [
            { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
            {
              type: "object",
              properties: { id: { anyOf: [{ type: "string" }, { type: "null" }] } },
              required: ["id"],
            },
          ],
        },
      },
      "/id",
    ),
    true,
  );
  // allOf where one variant has non-string /id must be refused.
  assert.equal(
    schemaPointerIsString(
      {
        schema: {
          allOf: [
            { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
            { type: "object", properties: { id: { type: "number" } }, required: ["id"] },
          ],
        },
      },
      "/id",
    ),
    false,
  );
  // Nullable intermediate object cannot guarantee /obj/id resolves in the null variant.
  assert.equal(
    schemaPointerIsString(
      {
        schema: {
          type: "object",
          properties: {
            obj: { type: ["object", "null"], properties: { id: { type: "string" } }, required: ["id"] },
          },
          required: ["obj"],
        },
      },
      "/obj/id",
    ),
    false,
  );
});

test("schemaPointerIsString refuses optional segments and branches that are not typed objects", () => {
  const req = (props, required) => ({ type: "object", properties: props, required });
  // Baseline: required at every level, string leaf.
  assert.equal(schemaPointerIsString({ schema: req({ a: req({ id: { type: "string" } }, ["id"]) }, ["a"]) }, "/a/id"), true);
  // Optional leaf (not in `required`): an output that can be absent from a success is refused.
  assert.equal(schemaPointerIsString({ schema: req({ id: { type: "string" } }, []) }, "/id"), false);
  assert.equal(schemaPointerIsString({ schema: { type: "object", properties: { id: { type: "string" } } } }, "/id"), false);
  // Optional intermediate segment.
  assert.equal(schemaPointerIsString({ schema: req({ a: req({ id: { type: "string" } }, ["id"]) }, []) }, "/a/id"), false);
  // `required` naming the segment on another level does not count.
  assert.equal(schemaPointerIsString({ schema: req({ a: req({ id: { type: "string" } }, []) }, ["a", "id"]) }, "/a/id"), false);
  // An anyOf branch with `properties.id` but no `type: "object"` is refused.
  assert.equal(
    schemaPointerIsString(
      { schema: { anyOf: [req({ id: { type: "string" } }, ["id"]), { properties: { id: { type: "string" } }, required: ["id"] }] } },
      "/id",
    ),
    false,
  );
  // An untyped root object is refused even with `required`.
  assert.equal(schemaPointerIsString({ schema: { properties: { id: { type: "string" } }, required: ["id"] } }, "/id"), false);
  // An anyOf branch where the segment is optional is refused.
  assert.equal(
    schemaPointerIsString({ schema: { anyOf: [req({ id: { type: "string" } }, ["id"]), req({ id: { type: "string" } }, [])] } }, "/id"),
    false,
  );
  // A combinator node whose own type is not object is refused.
  assert.equal(
    schemaPointerIsString({ schema: { type: "string", anyOf: [req({ id: { type: "string" } }, ["id"])] } }, "/id"),
    false,
  );
});

test("schemaPointerIsString decodes $ref tokens (RFC 6901) and fails closed on other references", () => {
  const obj = (ref) => ({ type: "object", properties: { id: { $ref: ref } }, required: ["id"] });
  // `foo~1bar` names the definition `foo/bar` (a number), not the one literally named `foo~1bar`.
  const definitions = { "foo/bar": { type: "number" }, "foo~1bar": { type: "string" }, "a~b": { type: "string" } };
  assert.equal(schemaPointerIsString({ schema: obj("#/definitions/foo~1bar"), definitions }, "/id"), false);
  // `~01` decodes to `~1` (`~1` first, then `~0`): the string definition named literally `foo~1bar`.
  assert.equal(schemaPointerIsString({ schema: obj("#/definitions/foo~01bar"), definitions }, "/id"), true);
  assert.equal(schemaPointerIsString({ schema: obj("#/definitions/a~0b"), definitions }, "/id"), true);
  // A nested, remote, malformed or cyclic reference resolves to nothing.
  for (const ref of ["#/definitions/foo/bar", "other.json#/definitions/a~0b", "#/definitions/a~b", "#/definitions/missing"]) {
    assert.equal(schemaPointerIsString({ schema: obj(ref), definitions }, "/id"), false, ref);
  }
  const cyclic = { x: { $ref: "#/definitions/y" }, y: { $ref: "#/definitions/x" } };
  assert.equal(schemaPointerIsString({ schema: obj("#/definitions/x"), definitions: cyclic }, "/id"), false);
  // A `$defs` reference looks only in `$defs`.
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/a~0b"), definitions }, "/id"), false);
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/a~0b"), $defs: definitions }, "/id"), true);
  // The fragment is percent-decoded before the pointer (RFC 6901 §6): `a%20b` is `a b`.
  const spaced = { "a b": { type: "number" }, "a%20b": { type: "string" } };
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/a%20b"), $defs: spaced }, "/id"), false);
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/a%2520b"), $defs: spaced }, "/id"), true);
  // An escaped `/` is still one token too many; a malformed escape resolves to nothing.
  const nested = { "foo/bar": { type: "string" }, foo: { type: "object" } };
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/foo%2Fbar"), $defs: nested }, "/id"), false);
  assert.equal(schemaPointerIsString({ schema: obj("#/$defs/a%2"), $defs: spaced }, "/id"), false);
});

test("extractStepArgs reads forms, optional and run lists, named consts included", () => {
  const src = `const NONE: &[&str] = &[];
const PROJECT: &[&str] = &["projectId"];
pub const KERNEL_STEP_ARGS: &[(&str, StepArgs)] = &[
    // comment
    ("asset.hash", StepArgs { forms: &[&["asset", "branch"], &["asset", "branch", "timeoutMs", "wait"]], optional: NONE, run: PROJECT }),
    ("job.ls", StepArgs { forms: &[&[]], optional: &["kind", "limit"], run: NONE }),
];`;
  assert.deepEqual(extractStepArgs(src), [
    { command: "asset.hash", forms: [["asset", "branch"], ["asset", "branch", "timeoutMs", "wait"]], optional: [], run: ["projectId"] },
    { command: "job.ls", forms: [[]], optional: ["kind", "limit"], run: [] },
  ]);
  assert.throws(() => extractStepArgs(src.replace("run: NONE", "run: ELSEWHERE")), /cannot parse/);
  assert.throws(() => extractStepArgs(src.replace('&["kind", "limit"]', "&[kind]")), /cannot parse/);
});

test("checkStepArgs ties every argument set to its RPC's payload schema", () => {
  const obj = (properties, required = []) => ({ schema: { type: "object", properties, required } });
  const payloads = new Map([
    ["branch.set", obj({ projectId: {}, txId: {}, branch: {}, name: {}, archived: {} }, ["projectId", "txId", "branch"])],
    ["fonts.status", { schema: { not: { type: "null" } } }],
  ]);
  const pairs = [{ command: "branch.rename", rpc: "branch.set" }, { command: "fonts.status", rpc: "fonts.status" }];
  const reserved = ["projectId", "txId"];
  const entry = (forms, optional = [], run = ["projectId", "txId"]) => [
    { command: "branch.rename", forms, optional, run },
    { command: "fonts.status", forms: [[]], optional: [], run: [] },
  ];
  checkStepArgs(entry([["branch", "name"]]), pairs, payloads, reserved);
  // A field the payload lacks, a payload-required field neither every form nor the run has.
  assert.throws(() => checkStepArgs(entry([["branch", "nmae"]]), pairs, payloads, reserved), /does not have/);
  assert.throws(() => checkStepArgs(entry([["name"]]), pairs, payloads, reserved), /requires "branch"/);
  assert.throws(() => checkStepArgs(entry([["branch", "name"]], [], ["projectId"]), pairs, payloads, reserved), /requires "txId"/);
  // Run fields are reserved ones and the step's own never; forms sorted; optional outside forms.
  assert.throws(() => checkStepArgs(entry([["branch", "name"]], [], ["name", "projectId", "txId"]), pairs, payloads, reserved), /not in RESERVED_STEP_ARGS/);
  assert.throws(() => checkStepArgs(entry([["branch", "name", "txId"]]), pairs, payloads, reserved), /both the run's and the step's/);
  assert.throws(() => checkStepArgs(entry([["name", "branch"]]), pairs, payloads, reserved), /not sorted/);
  assert.throws(() => checkStepArgs(entry([["branch", "name"]], ["name"]), pairs, payloads, reserved), /both in a form and optional/);
  // A no-argument RPC admits nothing; every step has an entry, in order.
  const bad = entry([["branch", "name"]]);
  bad[1] = { ...bad[1], optional: ["family"] };
  assert.throws(() => checkStepArgs(bad, pairs, payloads, reserved), /does not have/);
  assert.throws(() => checkStepArgs(entry([["branch", "name"]]).reverse(), pairs, payloads, reserved), /exactly the KERNEL_STEPS/);
});

test("committed steps.rs and steps_gen.rs match packages/contracts/registry.json and RPC result schemas", async () => {
  const produced = await outputs(REPO, "mirror");
  assert.equal(produced.length, 1);
  assert.equal(produced[0].path, files[0].path);
  const committed = readFileSync(join(REPO, files[0].path), "utf8");
  assert.equal(produced[0].text, committed);
  assert.deepEqual(await outputs(REPO, "index"), []);
});

test("render is deterministic and includes every (command, rpc) pair on its own line", () => {
  const pairs = [
    { command: "asset.hash", rpc: "asset.hash" },
    { command: "branch.new", rpc: "branch.create" },
  ];
  const a = render(pairs);
  const b = render(pairs);
  assert.equal(a, b);
  assert.match(a, /\("asset\.hash", "asset\.hash"\),/);
  assert.match(a, /\("branch\.new", "branch\.create"\),/);
});
