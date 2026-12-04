// `@finisher/plugin-sdk`: the TypeScript SDK for Finisher code plugins (sub-project 8 spec §3,
// §7.2; plan 8B Task 13). A plugin process is a worker of 5C's `plugin` family and speaks the
// `fin-jobs` envelope on stdin and stdout (plan 8B Decision 2) as plugin protocol 1.0 (arch D46):
// `hello` with `v` 1 and `plugin.protocol` "1.0", the job loop, `ready` after each job under a
// trailing `--warm`, typed host calls over `call`/`reply`, and files by named handle
// (`host.open`, `host.list`, `host.remove`; no host path reaches the plugin's code).
// Protocol types are generated into `@finisher/core-types`, never written here.
export { defineAnalyzer } from "./analyzer.ts";
export { ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzerCall, MAX_OUTPUT_BYTES, outputNameOk, unknownAnalyzer } from "./analyzer-io.ts";
export { defineFileCommands } from "./file-command.ts";
export { FILE_KIND, FILE_KIND_VERSION, FileCall, fileNameOk, MAX_EXPORT_BYTES, MAX_EXPORT_FILES, MAX_FILE_INPUT_BYTES, MAX_FILE_NAME_BYTES, MAX_RECEIPT_TEXT_BYTES, unknownFileCommand } from "./file-command-io.ts";
export { decodeUiRender, type SurfaceCall, type SurfaceHandler, UI_KIND, UI_KIND_VERSION, unknownSurface } from "./surface.ts";
export { blake3Hex } from "./blake3.ts";
export { ENVELOPE_VERSION, EXIT_HOST_GONE, EXIT_PROTOCOL, MAX_LINE_BYTES, SDK_MINOR } from "./envelope.ts";
export { codes, PluginError, toPluginError } from "./errors.ts";
export type { InputFile, OutputFile } from "./files.ts";
export { type DirEntry, type HandleFile, isHandle, MAX_PATH_BYTES, type PathRefusal, PLUGIN_PROTOCOL, pathRefusal, rootEnvName } from "./roots.ts";
export { type FetchOptions, Host, type HttpResponse, MAX_BODY_BYTES, PAGE_BYTES, type ProgressReport } from "./host.ts";
export {
  ALIVE_MS,
  type AnalyzerHandler,
  CANCEL_GRACE_MS,
  COMMAND_KIND,
  COMMAND_KIND_VERSION,
  type CommandHandler,
  type CommandResult,
  definePlugin,
  defineSurface,
  type FileCommandHandler,
  HOOK_KIND,
  HOOK_KIND_VERSION,
  type HookHandler,
  type HookResult,
  MODEL_FLOOR,
  MODEL_SCHEMA,
  type PluginDefinition,
  runPlugin,
  TX_FLOOR_FEATURE,
  toCommandOut,
  toHookOut,
} from "./runtime.ts";
// `HookRequest` is the plugin protocol's request: the project by id, never its folder (#439).
export type { AnalyzeResult, AnalyzeRun, ArtifactOut, FileInput, FileOutput, FileReceipt, FileResult, FileRun, FileTx, HandleInfo, HookReply, MediaPcm, MediaPcmReply, PluginHookRequest as HookRequest, PluginFile } from "@finisher/core-types";
