// The `media.*` rules of `RPC_SCOPES` (split from `scopes.ts` so new media RPCs have room; 6F
// Task 10 review S5), spread into it in place, unchanged. Types only from `scopes.ts` (a value
// import would be a cycle: `scopes.ts` spreads this at load).
import type { FinRpcTag, ResolverName, RuleOf } from "./scopes.ts";

type MediaTag = Extract<FinRpcTag, `media.${string}`>;

const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

export const MEDIA_SCOPES: { readonly [T in MediaTag]: RuleOf<T> } = {
  // Plan 6A Task 13. A look reads the project and submits a job (`jobs.submit` and the kind's own
  // `project.read`, spec §6.7); its frames go to `out`, which an agent or MCP principal may name only
  // inside its project's folder. It commits nothing, so it takes no branch write guard.
  // A read-only token gets the default place only: naming a folder (`out`) writes files where
  // the caller chooses, which takes `project.write` (owner decision, review of Tasks 11-12, M1).
  "media.look": {
    branchDefault: "main",
    scopes: ["project.read", "jobs.submit"],
    resolve: [...BRANCH, "outDir"],
    escalate: (p) => (p.out === undefined ? [] : ["project.write"]),
  },
  // What this machine's media worker can decode and draw on.
  "media.capabilities": { scopes: ["server.read"] },
  // The media cache (6B-1 Task 13): its status is the server's to read; evicting is the owner's, as
  // the other server-wide settings are (no new scope).
  "media.cache.status": { scopes: ["server.read"] },
  "media.cache.gc": { scopes: ["settings.admin"] },
  // 6B-1 Task 17: reach is the handler's (the entry's projects come from the cache index, not the
  // payload): `project.read`, and over one of the entry's projects, else `NOT_FOUND`.
  "media.url": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // Plan 6B-1 Task 11: reads the project and submits a job; commits nothing.
  "media.probeDeep": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6B-1 Task 14: a proxy reads the project and may submit a job; its status only reads.
  "media.proxy": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  "media.proxy.status": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  "media.previewFrames": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH }, // 6F Task 19: read-only preview frames (Decision 22).
  // Thumbnails and filmstrips (6B-1 Task 15): read the project, submit the job.
  "media.thumbs": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6B-2 Task 16: an analysis frame feed reads the project and submits the job.
  "media.frames": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 18: an asset's PCM feed reads the project and may submit a job.
  "media.pcm": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 19: an asset's waveform peaks, the same.
  "media.waveform": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6C Task 21: `fin listen` reads the project and submits a `media.listen` job.
  "media.listen": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  // 6E Task 14: reads and submits a job; `out` or `overwrite` writes: `project.write` (`exportScopes`).
  "media.render": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: [...BRANCH, "outFile"], escalate: (p) => (p.out === undefined && p.overwrite !== true ? [] : ["project.write"]) },
  "media.templates": { scopes: ["server.read"] }, // 6E Task 15: the templates, what this machine produces.
  // 6D Task 17: a write of the branch (one `asset.add` of a matte, committed by the job it runs).
  "media.matte.encode": { scopes: ["project.write", "jobs.submit"], resolve: BRANCH, writes: ["branch"] },
  // 6F Task 10: a verdict read; a miss starts the server's own check.
  "media.svgVerdict": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  // Arch D40 (plan arch-schema9 Task 7): mapping a linked folder is the owner's, gated as
  // `library.add` is (human-only, the console's challenge code; the root checked against a
  // device's roots). A linked folder grants nothing, but it relinks every asset under it, so
  // the handler is given the canonical folder that was checked (`folderRoot`), never the path.
  "media.folder.map": { scopes: ["library.admin"], resolve: ["folderRoot"] },
};
