// The package's public surface (arch-registries Task 10, #230): the barrel is `export *` lines
// over the feature files, and an `export *` silently drops a name two files both export. The
// runtime pin compares `index.js`'s names with this literal; the type pin (`tsc -p` of this
// package, `pnpm gates`) compares the values `index.d.ts` declares with the same literal and
// names every type-only export, so a dropped declaration fails to compile. Adding an export
// means adding it here.
import { expect, test } from "vitest";

import * as finNode from "../index.js";

/** `Object.keys(await import("../index.js")).sort()`. */
const EXPORT_NAMES = [
  "AnalysisCache",
  "CommitCancel",
  "Engine",
  "FontManager",
  "JobHost",
  "Journal",
  "MEDIA_READ_MAX",
  "MediaCache",
  "ModelStore",
  "PipeClient",
  "PipeServer",
  "PluginCommandArgs",
  "Registry",
  "Vault",
  "aclGrant",
  "aclGrantsForTest",
  "aclRevoke",
  "aclSweep",
  "analysisArtifactRef",
  "assetCheck",
  "assetPlace",
  "assetStage",
  "assetStageRewriteForTest",
  "blake3Hex",
  "blake3KeyedHex",
  "checkExportOutput",
  "checkPrivateDir",
  "checkServerDataLocal",
  "commitJobOutput",
  "createBeneath",
  "createPrivateFile",
  "decodePluginCall",
  "endCredential",
  "exportCommitBound",
  "exportFileMatches",
  "exportPreflight",
  "exportTemplateSupport",
  "exportVideoHardware",
  "generateIdentityKey",
  "identityKey",
  "jobKindVersions",
  "kindNames",
  "kindVersion",
  "libraryCanonicalRoot",
  "libraryProbeFile",
  "libraryProbeRoot",
  "libraryProbeStatus",
  "libraryProbeVersion",
  "libraryWatchStart",
  "lockExclusive",
  "makePrivateDir",
  "mediaFeedGpu",
  "mediaFeedSize",
  "mediaFramesPlan",
  "mediaPcmPlan",
  "mediaPreviewFramesPlan",
  "mediaProxyPlan",
  "mediaThumbsPlan",
  "mediaVersions",
  "mediaWavePlan",
  "mountPoints",
  "permissionRisks",
  "pipeClientOpenFlags",
  "placeContentOnce",
  "pluginCommandOutcome",
  "pluginHostFeatures",
  "pluginProjectView",
  "pluginRedactProject",
  "probe",
  "probeAsMatte",
  "probeBeneath",
  "processInfo",
  "processStartTime",
  "qrSvg",
  "qrText",
  "readBeneath",
  "renderFactsDigest",
  "resolveMemoryRule",
  "rpcMethods",
  "sandboxAgentCheck",
  "sandboxAgentDenyRead",
  "sandboxAgentGrants",
  "sandboxContainerDeleteForTest",
  "sandboxContainerSid",
  "sandboxExecPath",
  "sandboxHookCheck",
  "sandboxHookGrants",
  "sandboxPluginPackageCheck",
  "sandboxProjectContainer",
  "sandboxSessionGitConfig",
  "sandboxStatus",
  "sandboxToolchainBase",
  "sandboxVisitGrant",
  "selfSignedCert",
  "serverId",
  "serverIdentity",
  "spkiPin",
  "stagedBlake3",
  "templateFind",
  "templateList",
  "testHooks",
  "unixPeerPid",
  "validateJobParams",
  "validateManifest",
  "validatePrivacy",
  "workersBinaryPath",
] as const;

/**
 * Classes `index.d.ts` declares (the return types of `lockExclusive` and `createPrivateFile`)
 * that `index.js` does not export: values to TypeScript, absent at run time.
 */
const DECLARED_ONLY = ["PrivateFile", "ServerLock"] as const;

test("export_names_pin", async () => {
  expect(Object.keys(await import("../index.js")).sort()).toEqual([...EXPORT_NAMES]);
});

// The type pin: checked at compile time. `Extra` and `Missing` name the difference in the error.
type Declared = keyof typeof finNode;
type Pinned = (typeof EXPORT_NAMES)[number] | (typeof DECLARED_ONLY)[number];
type Extra = Exclude<Declared, Pinned>;
type Missing = Exclude<Pinned, Declared>;
const noExtra: [Extra] extends [never] ? true : Extra = true;
const noMissing: [Missing] extends [never] ? true : Missing = true;

/** Every type-only export: a name the barrel drops is a compile error here. */
export type TypeOnlyExports = [
  finNode.AclBrokerGrant,
  finNode.AclGrant,
  finNode.AnalysisCacheOpenReport,
  finNode.AnalysisCacheStatus,
  finNode.AnalysisCommitArgs,
  finNode.AnalysisCommitted,
  finNode.AnalysisEntry,
  finNode.AnalysisGcResult,
  finNode.AssetLimitKind,
  finNode.CacheGcResult,
  finNode.CacheStatus,
  finNode.CommitJobOptions,
  finNode.EngineMediaJobs,
  finNode.EntryMeta,
  finNode.FinNodeError,
  finNode.IdentityKey,
  finNode.JobGroupSpec,
  finNode.JobHostCaps,
  finNode.JobHostEvent,
  finNode.JobHostExitInfo,
  finNode.JobHostKillReason,
  finNode.JobHostOptions,
  finNode.JobHostQos,
  finNode.JobHostSendResult,
  finNode.JobMemoryRule,
  finNode.JobSpawnRequest,
  finNode.JobWatch,
  finNode.LibraryWatch,
  finNode.MediaCacheOpenReport,
  finNode.MediaPcmPlanRequest,
  finNode.MediaProxyPlanRequest,
  finNode.MediaThumbsPlanRequest,
  finNode.MediaWavePlanRequest,
  finNode.ModelSpec,
  finNode.ModelStoreOptions,
  finNode.PatchesPage,
  finNode.PipeEvent,
  finNode.PipeOptions,
  finNode.PrepareMediaOptions,
  finNode.PrepareRenderOptions,
  finNode.PrivateDirReport,
  finNode.ProcessFacts,
  finNode.RenderFactsOptions,
  finNode.SandboxMechanism,
  finNode.SandboxStatus,
  finNode.TickPoint,
  finNode.VaultBackend,
];

void noExtra;
void noMissing;
