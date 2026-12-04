import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  checkStepOutputs,
  checkStepTable,
  extractStepNames,
  extractStepOutputs,
  files,
  loadRpcResultSchemas,
  outputs,
  render,
  schemaPointerIsString,
  serverSideCommands,
} from "./workflow-steps.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

test("serverSideCommands excludes path-arg, empty-rpc, dynamic, file, tx.commit, and client-local commands", () => {
  const reg = {
    commands: [
      { id: "branch.new", composable: false, rpcs: [{ method: "branch.create" }], argKinds: {} },
      { id: "asset.add", composable: true, rpcs: [{ method: "tx.commit" }], argKinds: { path: "path" } },
      { id: "clip.insert", composable: true, rpcs: [{ method: "tx.commit" }], argKinds: {} },
      { id: "batch", composable: false, rpcs: [{ method: "tx.commit" }], argKinds: {} },
      { id: "try", composable: false, rpcs: [{ method: "branch.create" }], argKinds: {} },
      { id: "status", composable: false, rpcs: [{ method: "project.status" }], argKinds: {} },
      { id: "render", composable: false, rpcs: [{ method: "media.render" }], argKinds: { out: "path" } },
      { id: "view", composable: false, rpcs: [], argKinds: {} },
      { id: "plugin.file", composable: false, rpcs: [{ method: "plugin.file.run" }], argKinds: { from: "path", out: "path" } },
      { id: "plugin.files", composable: false, rpcs: [{ method: "plugin.file.list" }], argKinds: {} },
      { id: "plugin:<id>/<command>", dynamic: true, composable: false, rpcs: [{ method: "plugin.command.run" }], argKinds: {} },
      { id: "analysis.run", composable: false, rpcs: [{ method: "analysis.run" }], argKinds: {} },
      { id: "asset.reprobe", composable: false, rpcs: [{ method: "asset.reprobe" }, { method: "tx.commit" }], argKinds: {} },
    ],
  };
  assert.deepEqual(serverSideCommands(reg), ["analysis.run", "asset.reprobe", "branch.new"]);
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

test("serverSideCommands excludes client-local and tx.commit builder commands from registry.json", () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));
  const allowed = new Set(serverSideCommands(reg));
  for (const excluded of [
    "try",
    "try.keep",
    "try.drop",
    "status",
    "context",
    "asset.refresh",
    "plugin.install",
    "batch",
    "clip.insert",
    "item.split",
    "caption.split",
    "caption.merge",
  ]) {
    assert.ok(!allowed.has(excluded), `${excluded} must not be admitted as a server-side kernel step`);
  }
  for (const kept of [
    "branch.new",
    "project.status",
    "checkpoint",
    "analysis.run",
    "media.proxy",
    "asset.reprobe",
    "job.show",
  ]) {
    assert.ok(allowed.has(kept), `${kept} should be admitted as a server-side kernel step`);
  }
});

test("checkStepTable refuses client-side, client-local, tx.commit builder, file, dynamic, and unknown commands", () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));
  const allowed = serverSideCommands(reg);

  assert.doesNotThrow(() => checkStepTable(["branch.new", "project.status", "analysis.run", "asset.reprobe"], allowed, reg));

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
    ["clip.insert", /tx\.commit builder/i],
    ["batch", /tx\.commit builder/i],
    ["try", /client-local/i],
    ["try.keep", /client-local/i],
    ["try.drop", /client-local/i],
    ["status", /client-local/i],
    ["context", /client-local/i],
    ["asset.refresh", /client-local/i],
    ["plugin.install", /client-local/i],
    ["no.such.command", /not in .*registry\.json/i],
  ]) {
    assert.throws(() => checkStepTable([cmd], allowed, reg), re, `expected ${cmd} to be refused`);
  }
});

test("checkStepOutputs refuses outputs missing or non-string in the RPC result schema", async () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));
  const allowed = serverSideCommands(reg);
  const rpcSchemas = await loadRpcResultSchemas(REPO);

  assert.doesNotThrow(() =>
    checkStepOutputs(
      [
        { command: "branch.new", outputs: [{ name: "branch", kind: "Branch", pointer: "/branchInfo/id" }] },
        { command: "asset.hash", outputs: [{ name: "asset", kind: "Asset", pointer: "/asset" }, { name: "job", kind: "Job", pointer: "/job" }] },
      ],
      allowed,
      reg,
      rpcSchemas,
    ),
  );

  // `project.status` returns `branches` (an array) and has no `/branch` field.
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "project.status", outputs: [{ name: "branch", kind: "Branch", pointer: "/branch" }] }],
        allowed,
        reg,
        rpcSchemas,
      ),
    /does not resolve to a string id field/i,
  );
  assert.throws(
    () =>
      checkStepOutputs(
        [{ command: "project.status", outputs: [{ name: "branch", kind: "Branch", pointer: "/branches" }] }],
        allowed,
        reg,
        rpcSchemas,
      ),
    /does not resolve to a string id field/i,
  );
  // Root pointer `""` resolves on a bare-string result schema.
  assert.equal(schemaPointerIsString({ schema: { type: "string" } }, ""), true);
  assert.equal(schemaPointerIsString({ schema: { type: "object", properties: {} } }, ""), false);
});

test("committed steps.rs and steps_gen.rs match packages/contracts/registry.json and RPC result schemas", async () => {
  const produced = await outputs(REPO, "mirror");
  assert.equal(produced.length, 1);
  assert.equal(produced[0].path, files[0].path);
  const committed = readFileSync(join(REPO, files[0].path), "utf8");
  assert.equal(produced[0].text, committed);
  assert.deepEqual(await outputs(REPO, "index"), []);
});

test("render is deterministic and includes every command on its own line", () => {
  const a = render(["analysis.run", "branch.new"]);
  const b = render(["analysis.run", "branch.new"]);
  assert.equal(a, b);
  assert.match(a, /"analysis\.run",/);
  assert.match(a, /"branch\.new",/);
});
