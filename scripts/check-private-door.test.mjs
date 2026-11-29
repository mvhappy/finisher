// fc §2.4 gate 3, no private door (P0 Task 1): each rule on a small tree, then the repository.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { check, specRows } from "./check-private-door.mjs";

const SPEC = `### 2.3 Differences that are allowed: trust, never capability

| Difference | Bundled | Registry | Dev | Local | Source |
|---|---|---|---|---|---|
| What it is | a | b | c | d | e |
| Verified by | a | b | c | d | e |
| Installed and updated by | a | b | c | d | e |

### 2.4 The tests
`;
const ROWS = { whatItIs: "What it is", verifiedBy: "Verified by", installedBy: "Installed and updated by" };
const MANIFEST = JSON.stringify({ id: "@finisher/speech", version: "1.0.0" });

/** A small repository: `files` at their paths, the spec, a bundled manifest, a workspace package and `allow`. */
function repo(files, entries = [], rows = ROWS) {
  const root = mkdtempSync(join(tmpdir(), "private-door-"));
  const all = {
    "docs/specs/2026-11-15-plugins-first-class-design.md": SPEC,
    "resources/plugins/bundled/speech/finisher-plugin.json": MANIFEST,
    "packages/contracts/package.json": JSON.stringify({ name: "@finisher/contracts" }),
    "scripts/private-door-allow.json": JSON.stringify({ rows, entries }),
    ...files,
  };
  for (const [p, text] of Object.entries(all)) {
    mkdirSync(dirname(join(root, p)), { recursive: true });
    writeFileSync(join(root, p), text);
  }
  return root;
}

/** The violations of `files` (path to text) with `entries` allowed, `generated` paths skipped. */
function run(files, entries, opts = {}) {
  const root = repo(files, entries, opts.rows);
  try {
    return check(root, { generated: new Set(opts.generated ?? []) });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const HOST = "apps/finisherd/src/plugins/x.ts";
const ELSEWHERE = "apps/finisherd/src/agent/x.ts";
const CLIENT = "apps/finisherd/src/console/x.ts";
const rules = (out) => out.map((v) => v.match(/^PRIVATE_DOOR \S+:(\d+): (\S+):/)?.slice(1).join(" ") ?? v);

test("source_member_read_refused", () => {
  const out = run({ [HOST]: ["if (row.source === other) go();", "const k = row.source.kind ? 1 : 2;", 'if (row["source"] === s) go();', "if (!row?.source) go();", "const copy = { source: row.source };", "f(row.source);", "f(of[0]!.plugin.source);", "f(row!.source, x);"].join("\n") });
  assert.deepEqual(rules(out), ["1 S1", "2 S1", "3 S1", "4 S1"]);
});

const ROW_TYPES = 'export const PluginSourceSchema = Schema.Literals(["bundled", "registry", "dev"]);\nexport const InstalledRowSchema = Schema.Struct({\n  id: Schema.String,\n  source: PluginSourceSchema,\n});\nexport const PluginListSuccessSchema = Schema.Struct({\n  plugins: Schema.Array(InstalledRowSchema),\n});\n';

test("row_passed_to_another_module_is_plugin_code", () => {
  // A host file outside plugins/ that is handed a row and decides on its source is caught by
  // the import rule: it imports a row type (derived from the contracts, here through a list
  // result that holds rows, or from plugins/tables.ts); another plugins/ module (a constant) does not count.
  const out = run({
    "packages/contracts/src/plugins.ts": ROW_TYPES,
    "apps/finisherd/src/agent/a.ts": ['import type { PluginListSuccess } from "@finisher/contracts";', "if (row.source === other) go();"].join("\n"),
    "apps/finisherd/src/agent/b.ts": ['import type { InstalledFull } from "../plugins/tables.ts";', "if (row.source === other) go();"].join("\n"),
    "apps/finisherd/src/agent/c.ts": ['import type { FinError } from "@finisher/contracts";', "if (row.source === other) go();"].join("\n"),
    "apps/finisherd/src/plugins/tables.ts": "export interface InstalledFull extends InstalledRow {\n  readonly dir: string;\n}\n",
    "apps/finisherd/src/agent/d.ts": ['import { bundledAgentsPack } from "../plugins/bundled-packs.ts";', "if (info.source === other) go();"].join("\n"),
  });
  assert.deepEqual(out.map((v) => v.split(": ").slice(0, 2).join(": ")), ["PRIVATE_DOOR apps/finisherd/src/agent/a.ts:2: S1", "PRIVATE_DOOR apps/finisherd/src/agent/b.ts:2: S1"]);
});

test("row_outside_plugin_code_caught_by_the_literal_backstop", () => {
  const out = run({ "packages/contracts/src/plugins.ts": ROW_TYPES, [ELSEWHERE]: ['if (row.source === "dev") go();', "if (row.source === other) go();"].join("\n") });
  assert.deepEqual(rules(out), ["1 P1"]);
});

test("source_destructuring_refused", () => {
  const out = run({ [HOST]: ["const { source } = row;", "const { id, bundled } = p;", "const { source: s } = row;", "const { kind } = row;"].join("\n") });
  assert.deepEqual(rules(out), ["1 S2", "2 S2", "3 S2"]);
});

test("source_includes_has_refused", () => {
  const out = run({ [HOST]: ["if (KINDS.includes(row.source)) go();", "if (bundledIds.has(id)) go();", "if (names.has(id)) go();"].join("\n") });
  assert.deepEqual(rules(out), ["1 S3", "2 S3"]);
});

test("source_literal_compare_refused", () => {
  const out = run({
    [ELSEWHERE]: ['if (row.source === "bundled") go();', 'if ("dev" !== p.source) go();', 'if (plan.source.kind === "registry") go();', "switch (row.source) {", '  case "dev":', "}", 'if (info.source === "settings") go();', 'if (provider === "local") go();'].join("\n"),
  });
  assert.deepEqual(rules(out), ["1 P1", "2 P1", "3 P1", "4 P1"]);
});

test("derived_bundled_flag_refused", () => {
  const out = run({ [ELSEWHERE]: ["if (r.plugin.bundled) go();", "if (bundled?.(id)) go();", "if (deps.bundled(id)) go();", "const x = { bundled: true };"].join("\n") });
  assert.deepEqual(rules(out), ["1 P3", "2 P3", "3 P3"]);
});

test("dev_prefix_check_refused", () => {
  const out = run({ [ELSEWHERE]: ['if (id.startsWith("@dev/")) go();', "const ok = is_reserved(p);", "if (RESERVED_PUBLISHERS.length) go();", "if (DEV_PUBLISHER) go();", 'if (m.publisher() === "finisher") go();'].join("\n") });
  assert.deepEqual(rules(out), ["1 P4", "2 P4", "3 P4", "4 P4", "5 P4"]);
});

test("plugin_id_literal_refused", () => {
  const out = run({ [ELSEWHERE]: ['const a = "@finisher/speech";', "const b = 'finisher/speech';", 'const c = "@official/thing";', 'const d = "@finisher/agents:editor";', 'const e = "finisher/speech:speech";', 'const f = "@acme/agents:editor";'].join("\n") });
  assert.deepEqual(rules(out), ["1 P5", "2 P5", "3 P5", "4 P5", "5 P5"]);
});

test("versioned_labels_are_not_ids", () => {
  const out = run({ [ELSEWHERE]: ['"fin/approval-args/v1";', '"finisherd/hello/v2";', '"finisher/secrets/v2";', '"system/init";', '"finisher/speech/speech";', '"system:bundled";'].join("\n") });
  assert.deepEqual(out, []);
});

test("workspace_package_names_are_not_ids", () => {
  const out = run({ [ELSEWHERE]: ['import type { FinError } from "@finisher/contracts";', 'import { x } from "@finisher/contracts/sub";'].join("\n") });
  assert.deepEqual(out, []);
});

test("alias_of_source_compare_refused", () => {
  const out = run({ [ELSEWHERE]: ['const bundled = row.source === "bundled";', "const other = 1;", "return bundled ? a : b;"].join("\n") });
  assert.deepEqual(rules(out), ["1 P1", "3 taint"]);
});

test("tainted_constant_refused", () => {
  const out = run({
    "apps/finisherd/src/analysis/a.ts": 'export const SPEECH_PLUGIN = "@finisher/speech";\n',
    "apps/finisherd/src/agent/b.ts": ['import { SPEECH_PLUGIN } from "../analysis/a.ts";', "if (id === SPEECH_PLUGIN) go();"].join("\n"),
    "apps/finisherd/src/agent/c.ts": ['import { SPEECH_PLUGIN as S } from "../analysis/a.ts";', "if (id === S) go();"].join("\n"),
    [HOST]: ['export const BUNDLED_BY = { kind: "system", id: "bundled", source: row.source === "bundled" };', "const by = BUNDLED_BY.id;"].join("\n"),
  });
  assert.deepEqual(out.map((v) => v.split(": ").slice(0, 2).join(": ")).sort(), [
    "PRIVATE_DOOR apps/finisherd/src/agent/b.ts:2: taint",
    "PRIVATE_DOOR apps/finisherd/src/agent/c.ts:2: taint",
    "PRIVATE_DOOR apps/finisherd/src/analysis/a.ts:1: P5",
    "PRIVATE_DOOR apps/finisherd/src/plugins/x.ts:1: P1",
    "PRIVATE_DOOR apps/finisherd/src/plugins/x.ts:2: taint",
  ]);
});

test("stand_in_comparison_refused", () => {
  const out = run({
    [HOST]: ['export const DEV_TREE_HASH = "dev";', "if (row.treeHash === DEV_TREE_HASH) go();", 'if (row.byId === "bundled") go();', "if (row.registryId === undefined) return;", "const r = row.registryId == null ? [] : more();"].join("\n"),
  });
  assert.deepEqual(rules(out), ["2 standIn", "3 standIn", "4 standIn", "5 standIn"]);
});

test("registry_id_copy_through_allowed", () => {
  const out = run({ [HOST]: ["const x = { ...(r.registryId === undefined ? {} : { registryId: r.registryId }) };", "const y = { ...(p.registryId == null ? {} : { registryId: p.registryId }) };", "return { ...(registryId === null ? {} : { registryId }) };", "if (row.registryId !== undefined && rootOf(row.registryId) !== root) go();"].join("\n") });
  assert.deepEqual(out, []);
});

test("comments_stripped_not_skipped", () => {
  const out = run({ [ELSEWHERE]: ['/* a note */ if (row.source === "dev") go();', "/*", ' if (row.source === "dev") go();', "*/", '// if (row.source === "dev") go();', 'const s = "// not a comment"; if (x.source === "dev") go();'].join("\n") });
  assert.deepEqual(rules(out), ["1 P1", "6 P1"]);
});

test("tests_and_generated_not_read", () => {
  const bad = 'if (row.source === "dev") go();\n';
  const out = run(
    { "apps/finisherd/test/x.test.ts": bad, "apps/finisherd/src/x.test.ts": bad, "crates/a/tests/x.rs": bad, "apps/finisherd/src/fixtures/x.ts": bad, "packages/contracts/src/generated/x.ts": bad },
    [],
    { generated: ["packages/contracts/src/generated/x.ts"] },
  );
  assert.deepEqual(out, []);
});

const entry = (o) => ({ path: ELSEWHERE, rule: "P1", sites: 1, row: "whatItIs", why: "a test", ...o });

test("allowed_file_over_its_count_refused", () => {
  const out = run({ [ELSEWHERE]: 'if (a.source === "dev") go();\nif (b.source === "dev") go();\n' }, [entry({})]);
  assert.equal(out.length, 1);
  assert.match(out[0], /^PRIVATE_DOOR apps\/finisherd\/src\/agent\/x\.ts: P1: 2 sites, the allow-list has 1/);
});

test("site_moves_within_file_allowed", () => {
  assert.deepEqual(run({ [ELSEWHERE]: 'const a = 1;\nif (a.source === "dev") go();\n' }, [entry({})]), []);
  assert.deepEqual(run({ [ELSEWHERE]: 'if (a.source === "dev") go();\nconst a = 1;\n' }, [entry({})]), []);
});

test("entry_names_its_rule", () => {
  const out = run({ [ELSEWHERE]: 'if (a.source === "dev") go();\n' }, [entry({ rule: "P3" })]);
  assert.deepEqual(rules(out).sort(), ["1 P1", "PRIVATE_DOOR apps/finisherd/src/agent/x.ts: P3: the entry matches no site (stale)"].sort());
});

test("stale_entry_refused", () => {
  const out = run({ [ELSEWHERE]: "const a = 1;\n" }, [entry({})]);
  assert.deepEqual(out, ["PRIVATE_DOOR apps/finisherd/src/agent/x.ts: P1: the entry matches no site (stale)"]);
});

test("entry_without_row_refused", () => {
  const out = run({ [ELSEWHERE]: 'if (a.source === "dev") go();\n' }, [entry({ row: "nowhere" })]);
  assert.deepEqual(out, ["PRIVATE_DOOR apps/finisherd/src/agent/x.ts: P1: row nowhere is not a §2.3 row, `conversion` or `debt`"]);
});

test("debt_without_closer_refused", () => {
  const ok = run({ [ELSEWHERE]: 'if (a.source === "dev") go();\n' }, [entry({ row: "debt", closes: "P0 Task 11" })]);
  assert.deepEqual(ok, []);
  const out = run({ [ELSEWHERE]: 'if (a.source === "dev") go();\n' }, [entry({ row: "debt", closes: "when someone gets to it" })]);
  assert.deepEqual(out, ["PRIVATE_DOOR apps/finisherd/src/agent/x.ts: P1: a debt entry names the task that closes it (closes: \"<plan> Task <n>\")"]);
});

test("client_bundled_id_refused_with_no_allow_list", () => {
  const out = run({ [CLIENT]: 'const a = "@finisher/speech";\n' }, [entry({ path: CLIENT, rule: "P5" })]);
  assert.deepEqual(rules(out).sort(), ["1 P5", "PRIVATE_DOOR apps/finisherd/src/console/x.ts: P5: a client path is never allowed a plugin id or BUNDLED_PLUGINS (fc §14.0 answer 6)"].sort());
});

test("client_source_display_through_module", () => {
  assert.deepEqual(run({ [CLIENT]: "const of = whatItIs.ofRow(p);\n" }), []);
  assert.deepEqual(rules(run({ [CLIENT]: 'const from = p.source.kind === "registry" ? 1 : 2;\n' })), ["1 P1"]);
  assert.deepEqual(rules(run({ "apps/finisherd/src/console/plugin-x.ts": "const from = p.source.kind ? 1 : 2;\n" })), ["1 S1"]);
});

test("rows_match_spec_table", () => {
  const root = repo({});
  try {
    assert.deepEqual(specRows(root), ["What it is", "Verified by", "Installed and updated by"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
  const out = run({}, [], { rows: { whatItIs: "What it is", installedBy: "Installed and updated by", verifiedBy: "Verified by" } });
  assert.deepEqual(out, ["PRIVATE_DOOR scripts/private-door-allow.json: rows: the rows are not fc §2.3's, in order: expected What it is | Verified by | Installed and updated by"]);
});

test("real_tree_passes", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  assert.deepEqual(check(root), []);
});
