// Regenerates schema/fin-core.schema.json (fin-core's types plus the envelope types of fin-store and
// fin-probe: fin-store's `export_schema` example), src/generated/index.ts (from the schema) and the
// contracts' Effect schemas of the RPC results (`packages/contracts/src/generated/schemas.ts`, by
// `src/codegen/effect.ts`) and the plugin SDK's model constants (`packages/plugin-sdk/src/generated/
// model.ts`: the schema its ops are stamped with and that schema's floor, #720; the SDK bundles
// without core-types at run time). `--out <dir>` writes them all under <dir> (the contracts and
// SDK files at `<dir>/../contracts/...` and `<dir>/../plugin-sdk/...`) instead of the packages,
// for the drift gate.
// Deterministic: no timestamps, sorted keys, fixed banner. Needs no network.
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";
import { effectSchemas } from "../src/codegen/effect.ts";
import { forTypeScript } from "../src/codegen/jstt-input.ts";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(pkg, "../..");
const i = process.argv.indexOf("--out");
const out = i === -1 ? pkg : resolve(process.argv[i + 1]);

/**
 * The RPC results contracts validate with generated Effect schemas (with what they reference),
 * and the definitions passed through unvalidated: `CommittedTx` (the record, its `Tx`, ops and
 * diff: ~100 fin-core model definitions that fin-core has validated on commit; the contracts
 * never decode one) stays `Schema.Unknown`, typed as the generated `CommittedTx`, and so does
 * `PatchRecord` (#320: `patches.subscribe`'s element, the model's values fin-core produced), and
 * `CommitAnswer` (`tx.commit`'s: a `CommittedTx` with `deduped` on a plan of a committed txId, #617).
 */
const ROOTS = [
  "ProjectStatus",
  "ProjectStatusView",
  "VerifyReport",
  "RebuildReport",
  "CompactReport",
  "BranchCreated",
  "BranchView",
  "Conflict",
  "HistoryLog",
  "HistoryResult",
  "MergeReport",
  "RecoverReport",
  "Probe",
  // Arch D40: where `asset.probe` found the file (its answer's `location`, `contracts/workspace.ts`).
  "AssetLocation",
  // 7F: the hook protocol (the contracts' `HookEvent` is this generated schema).
  "HookEvent",
  "HookReply",
  "HookRequest",
  // #320: `patches.subscribe`'s element (opaque, below).
  "PatchRecord",
  // #617: `tx.commit`'s answer (opaque, below).
  "CommitAnswer",
  // #571: a review's `plan` (`contracts/review-rpcs.ts`).
  "ReviewPlan",
  // #740 review B2: the media job results the RPCs relay, renamed at the wire (#571, #771;
  // `contracts/media-results.ts` types the answers from these).
  "LookResult",
  "ListenResult",
  "MediaCapabilities",
  "ProbeDeepResult",
  "RenderResult",
  "PreflightReport",
  // #740 review B2: the other results the RPCs relay as Rust wrote them (each RPC's contract
  // types its answer from these; the media ones in `contracts/media-results.ts`).
  "AudioPlan",
  "CacheGcResult",
  "CacheStatus",
  "ConsentState",
  "DiagnosticsReport",
  "FontsPlan",
  "FontsStatus",
  "FramePlan",
  "Listing",
  "MatteEncodeResult",
  "ModelEvent",
  "ModelChoiceEvent",
  "PcmResult",
  "PluginCommandList",
  // 8L Task 7: `plugin.file.list` and `plugin.file.run` (`contracts/rpc/plugin-files.ts`).
  "PluginFileList",
  "PluginFileRunResult",
  "PluginInfo",
  "ProxyResult",
  "ProxyStatus",
  "PurgeReport",
  "RefreshReport",
  "RegistryList",
  "RegistryStatus",
  "WaveResult",
  // 8C Task 17: `analysis.marks`'s marks (`contracts/analysis.ts`).
  "Marks",
  // #618: the agent enums the journal writer sends on fin-core's wire forms (contracts' `Harness`,
  // `Mode`, `Weights`, `CostBasis`, `ApprovalKind` are these).
  "Harness",
  "AgentMode",
  "Weights",
  "CostBasis",
  "ApprovalKind",
  // #877: the permissions of a pending update's diff and a bundled plugin's notice
  // (`contracts/plugins.ts`), the closed set fin-plugin-api parses.
  "Permission",
  // 8J Task 7: a saved prompt as its file writes it (`contracts/saved-prompts.ts`; fin-plugin-api).
  "SavedPrompt",
  // 8K Task 7: `plugin.ui.contributions`' answer (`contracts/plugin-ui.ts`; fin-plugin-api).
  "PluginUiContributions",
  // 8K Task 8: `plugin.ui.render`'s answer (`contracts/plugin-ui.ts`; fin-plugin-api).
  "PluginUiRenderResult",
  // 8K Task 9: `plugin.ui.subscribe`'s items (`contracts/plugin-ui.ts`; fin-plugin-api).
  "PluginUiStreamItem",
  // 8K Task 10: `plugin.ui.actions`', `plugin.ui.card`'s and `plugin.ui.edit.list`'s answers.
  "PluginUiActions",
  "PluginUiCard",
  "PluginUiEditList",
];
// Stored types (the output conventions' `STORED_DEFS`, #740): passed through, never re-typed.
// `UiContributions` (8K Task 7, `plugin.ui.contributions`' `ui`): a manifest's `contributes.ui`
// that fin-plugin-api validated on install; its expression and binding unions have no const tag.
const OPAQUE = ["CommittedTx", "PatchRecord", "CommitAnswer", "AnyPayload", "AudioPlan", "FramePlan", "Op", "UiContributions"];

const cargo = spawnSync("cargo", ["run", "-q", "-p", "fin-store", "--example", "export_schema"], {
  cwd: repo,
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});
if (cargo.status !== 0) {
  process.stderr.write(cargo.stderr);
  process.exit(cargo.status ?? 1);
}

const banner =
  "/* eslint-disable */\n/**\n * Generated from schema/fin-core.schema.json by scripts/generate.mjs.\n * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/core-types generate`.\n */";
const schema = JSON.parse(cargo.stdout);
const version = schema["x-schemaVersion"];
if (!Number.isInteger(version)) throw new Error("the schema names no x-schemaVersion");
const minReader = schema["x-minReaderSchema"];
if (!Number.isInteger(minReader) || minReader > version) throw new Error("the schema names no x-minReaderSchema at or below x-schemaVersion");
const ts =
  (await compile(forTypeScript(schema), "FinCore", {
    bannerComment: banner,
    unreachableDefinitions: true,
    additionalProperties: false,
    cwd: pkg,
  })) +
  `\n/**\n * The schema version of the model and ops (fin-core's \`SCHEMA_VERSION\`): a client's \`Tx.schemaVersion\`.\n */\nexport const SCHEMA_VERSION = ${version};\n`;
const effect = effectSchemas(schema, {
  roots: ROOTS,
  opaque: OPAQUE,
  typesModule: "@finisher/core-types",
  typesSource: ts,
  banner: banner.replace(
    "by scripts/generate.mjs.",
    "by packages/core-types/scripts/generate.mjs\n * (src/codegen/effect.ts): the Effect schemas of the RPC results, each checked against its generated type.",
  ),
});

const contracts = join(out, "../contracts/src/generated");
mkdirSync(join(out, "schema"), { recursive: true });
mkdirSync(join(out, "src/generated"), { recursive: true });
mkdirSync(contracts, { recursive: true });
writeFileSync(join(out, "schema/fin-core.schema.json"), cargo.stdout);
writeFileSync(join(out, "src/generated/index.ts"), ts);
writeFileSync(join(contracts, "schemas.ts"), effect);
// fin-core's `floor_for(SCHEMA_VERSION)`: the floor beside the version, absent when it is the version.
const floor = minReader < version ? String(minReader) : "undefined";
const sdk = join(out, "../plugin-sdk/src/generated");
mkdirSync(sdk, { recursive: true });
writeFileSync(
  join(sdk, "model.ts"),
  `${banner}\n\n/** The fin-core model schema this SDK's ops and types are written in (core-types' \`SCHEMA_VERSION\`). */\nexport const MODEL_SCHEMA = ${version};\n\n/**\n * The oldest model schema that reads ops of \`MODEL_SCHEMA\` (fin-core's \`floor_for\`, #720), stamped as\n * \`minSchemaVersion\` beside it; \`undefined\` when it is \`MODEL_SCHEMA\` itself (after a breaking step).\n */\nexport const MODEL_FLOOR: number | undefined = ${floor};\n`,
);
