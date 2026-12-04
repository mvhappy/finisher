import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  checkStepTable,
  extractStepNames,
  files,
  outputs,
  render,
  serverSideCommands,
} from "./workflow-steps.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

test("serverSideCommands excludes path-arg, empty-rpc, dynamic, and file commands", () => {
  const reg = {
    commands: [
      { id: "branch.new", rpcs: [{ method: "branch.create" }], argKinds: {} },
      { id: "asset.add", rpcs: [{ method: "tx.commit" }], argKinds: { path: "path" } },
      { id: "render", rpcs: [{ method: "media.render" }], argKinds: { out: "path" } },
      { id: "view", rpcs: [], argKinds: {} },
      { id: "plugin.file", rpcs: [{ method: "plugin.file.run" }], argKinds: { from: "path", out: "path" } },
      { id: "plugin.files", rpcs: [{ method: "plugin.file.list" }], argKinds: {} },
      { id: "plugin:<id>/<command>", dynamic: true, rpcs: [{ method: "plugin.command.run" }], argKinds: {} },
      { id: "analysis.run", rpcs: [{ method: "analysis.run" }], argKinds: {} },
    ],
  };
  assert.deepEqual(serverSideCommands(reg), ["analysis.run", "branch.new"]);
});

test("extractStepNames parses declared kernel steps from KERNEL_STEP_OUTPUTS", () => {
  const sample = `
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[(&str, OutputIdKind)])] = &[
    ("branch.new", &[("branch", OutputIdKind::Branch)]),
    ("analysis.run", &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)]),
];
`;
  assert.deepEqual(extractStepNames(sample), ["branch.new", "analysis.run"]);
});

test("checkStepTable refuses client-side, file, dynamic, and unknown commands", () => {
  const reg = JSON.parse(readFileSync(join(REPO, "packages/contracts/registry.json"), "utf8"));
  const allowed = serverSideCommands(reg);

  assert.doesNotThrow(() => checkStepTable(["branch.new", "clip.insert", "analysis.run"], allowed, reg));

  for (const bad of [
    ["asset.add", /path argument/i],
    ["render", /path argument/i],
    ["look", /path argument/i],
    ["project.create", /path argument/i],
    ["view", /client-only|no server RPC/i],
    ["help", /client-only|no server RPC/i],
    ["plugin.file", /file command/i],
    ["plugin.files", /file command/i],
    ["plugin:<id>/<command>", /dynamic/i],
    ["no.such.command", /not in .*registry\.json/i],
  ]) {
    assert.throws(() => checkStepTable([bad[0]], allowed, reg), bad[1], `expected ${bad[0]} to be refused`);
  }
});

test("committed steps.rs and steps_gen.rs match packages/contracts/registry.json", async () => {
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
