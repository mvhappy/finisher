// The package entry point keeps every name it exported before #345 split index.js into area
// modules, each of the same kind: a split that drops or retypes one fails here (test-hooks
// build). New exports are free to appear.
import { expect, test } from "vitest";

import * as finNode from "../index.js";

const EXPECTED: Record<string, string[]> = {
  function: [
    "AnalysisCache",
    "CommitCancel",
    "Engine",
    "FontManager",
    "JobHost",
    "Journal",
    "MediaCache",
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
    "exportTemplateSides",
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
    "mediaPcmPlan",
    "mediaProxyPlan",
    "mediaThumbsPlan",
    "mediaVersions",
    "mediaWavePlan",
    "mountPoints",
    "permissionRisks",
    "pipeClientOpenFlags",
    "placeContentOnce",
    "pluginCommandOutcome",
    "pluginProjectView",
    "pluginRedactPaths",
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
    "sandboxHardenProcess",
    "sandboxHookCheck",
    "sandboxHookGrants",
    "sandboxProjectContainer",
    "sandboxProtectSecret",
    "sandboxProtectServerData",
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
    "unixPeerPid",
    "validateJobParams",
    "validateManifest",
    "validatePrivacy",
    "workersBinaryPath",
  ],
  number: [
    "MEDIA_READ_MAX",
  ],
  object: [
    "testHooks",
  ],
};

test("the entry point keeps its exports and their kinds", () => {
  const exported = finNode as Record<string, unknown>;
  const missing: string[] = [];
  for (const [kind, names] of Object.entries(EXPECTED)) {
    for (const name of names) if (!(name in exported) || typeof exported[name] !== kind) missing.push(`${name}: ${kind}`);
  }
  expect(missing).toEqual([]);
});

test("journal.js exports what journal.d.ts declares", async () => {
  const journal = (await import("../journal.js")) as Record<string, unknown>;
  for (const name of ["Journal", "rpcMethods", "blake3Hex", "blake3KeyedHex", "kindNames", "kindVersion", "validatePrivacy"]) {
    expect(typeof journal[name], name).toBe("function");
  }
});
