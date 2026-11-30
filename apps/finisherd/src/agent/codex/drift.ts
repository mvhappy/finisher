// The drift policy against the vendored protocol (#874, judge decisions of 2026-11-30; replaces
// 010df00f3's version rule): detection asks the user's Codex for its own protocol schema
// (`codex app-server generate-json-schema --experimental --out <dir>`, the bundle sessions speak:
// they initialize with `experimentalApi`), kept per binary identity, and diffs it
// (`schema-diff.ts`) against `vendor/codex/<pin>/schema-experimental/`:
// - **identical**: runs, silently, whatever version it reports;
// - **only additive** (new methods, optional fields, enum values outside approval and sandbox
//   types): runs with the `untestedVersion` warning and a session notice once per version per
//   server, both naming what was added;
// - **any change to an approval or sandbox message**: refused `PROVIDER_VERSION {reason:
//   "approvalOrSandbox", changed}`, naming the types;
// - **any removal or incompatible change** elsewhere: refused `PROVIDER_VERSION {reason:
//   "incompatible", changed}`;
// - **no schema** (the CLI has no such command, fails, or writes no bundle): refused
//   `PROVIDER_VERSION {reason: "noSchema"}`.
// The version is reported in each message; it decides nothing.
import { mkdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { diffCodexSchema } from "./schema-diff.ts";

const HARNESS = "codex";
/** The bundle file the schema directory holds. */
export const SCHEMA_BUNDLE = "codex_app_server_protocol.schemas.json";
/** The largest bundle read (0.167.0's is about 0.9 MB). */
const BUNDLE_CAP = 32 * 1024 * 1024;
/** How many names a message lists before "and N more". */
const LISTED = 8;

const REPO = fileURLToPath(new URL("../../../../../", import.meta.url));
const references = new Map<string, unknown>();

/** The vendored bundle of `pinned` (`vendor/codex/<pinned>/schema-experimental/`), read once. */
export function referenceSchema(pinned: string): unknown {
  let r = references.get(pinned);
  if (r === undefined) {
    r = JSON.parse(readFileSync(join(REPO, "vendor/codex", pinned, "schema-experimental", SCHEMA_BUNDLE), "utf8")) as unknown;
    references.set(pinned, r);
  }
  return r;
}

/** `names` for a message: the first `LISTED`, then how many more. */
export const listed = (names: readonly string[]): string => (names.length <= LISTED ? names.join(", ") : `${names.slice(0, LISTED).join(", ")} and ${names.length - LISTED} more`);

/** What detection does with a Codex whose schema is `candidate` (module docs). */
export type SchemaVerdict = { readonly added: readonly string[] } | { readonly problem: FinError };

const fix = (pinned: string) => `install Codex ${pinned} (\`npm install -g @openai/codex@${pinned}\`), or a Finisher tested with this Codex`;

export function codexSchemaVerdict(reference: unknown, candidate: unknown, version: string, pinned: string): SchemaVerdict {
  const bundle = typeof candidate === "object" && candidate !== null && typeof (candidate as { definitions?: unknown }).definitions === "object" ? candidate : undefined;
  if (bundle === undefined) {
    return {
      problem: finError("PROVIDER_VERSION", `Codex ${version} did not give its protocol schema (codex app-server generate-json-schema), so Finisher cannot check it against ${pinned}, the version it is tested with`, { harness: HARNESS, version, pinned, reason: "noSchema" }, fix(pinned)),
    };
  }
  const d = diffCodexSchema(reference, bundle);
  if (d.sensitive.length > 0) {
    return {
      problem: finError(
        "PROVIDER_VERSION",
        `Codex ${version} changes approval or sandbox messages against ${pinned}, the version this Finisher is tested with: ${listed(d.sensitive)}`,
        { harness: HARNESS, version, pinned, reason: "approvalOrSandbox", changed: d.sensitive },
        fix(pinned),
      ),
    };
  }
  if (d.incompatible.length > 0) {
    return {
      problem: finError(
        "PROVIDER_VERSION",
        `Codex ${version} removes or changes protocol Finisher reads against ${pinned}, the version it is tested with: ${listed(d.incompatible)}`,
        { harness: HARNESS, version, pinned, reason: "incompatible", changed: d.incompatible },
        fix(pinned),
      ),
    };
  }
  return { added: d.added };
}

// Answers kept per binary identity (`detect.ts`'s key: path, device, inode, mtime, size).
const kept = new Map<string, Promise<unknown>>();

/** Forgets the kept schemas (`invalidateCodexDetection`). */
export function invalidateSchemaCache(): void {
  kept.clear();
}

/** Whether a schema is kept for `key` (detection opens no sandbox for it then). */
export const schemaKnown = (key: string | undefined): boolean => key !== undefined && kept.has(key);

/** `source`'s answer for the binary `key` names, asked once per identity (none: every time). */
export function schemaFor(key: string | undefined, source: () => Promise<unknown>): Promise<unknown> {
  if (key === undefined) return source().catch(() => undefined);
  let r = kept.get(key);
  if (r === undefined) {
    r = source().catch(() => undefined);
    kept.set(key, r);
    // A failed read is not kept: the next detection asks again.
    void r.then((v) => {
      if (v === undefined && kept.get(key) === r) kept.delete(key);
    });
  }
  return r;
}

/** The bundle `dir` holds, parsed, or `undefined` (missing, too large, not JSON). */
export function readBundle(dir: string): unknown {
  try {
    const f = join(dir, SCHEMA_BUNDLE);
    if (statSync(f).size > BUNDLE_CAP) return undefined;
    return JSON.parse(readFileSync(f, "utf8")) as unknown;
  } catch {
    return undefined;
  }
}

/** The arguments that make Codex write its schema into `dir`. */
export const schemaArgs = (dir: string): string[] => ["app-server", "generate-json-schema", "--experimental", "--out", dir];

/** A fresh folder for one schema run, under the sandbox's workspace. */
export function schemaDir(workspace: string): string {
  const dir = join(workspace, `codex-schema-${process.pid}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  return dir;
}

/** What `runSchema` needs of a started process (`SandboxedChild`). */
export interface SchemaChild {
  readonly stdin: { end(): void };
  readonly stdout: { resume(): void };
  readonly stderr: { resume(): void };
  readonly exited: Promise<{ readonly code: number | null }>;
  kill(signal?: NodeJS.Signals): void;
}

/**
 * The schema the started `codex app-server generate-json-schema … --out dir` wrote, once it exits
 * 0 within `ms`; else `undefined` (no such command, a failure, a timeout: the child is killed).
 */
export async function runSchema(child: SchemaChild, dir: string, ms: number): Promise<unknown> {
  child.stdin.end();
  child.stdout.resume();
  child.stderr.resume();
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<"timeout">((resolve) => (timer = setTimeout(() => resolve("timeout"), ms)));
  const r = await Promise.race([child.exited.catch(() => ({ code: null })), late]);
  clearTimeout(timer);
  if (r === "timeout") {
    child.kill("SIGKILL");
    await child.exited.catch(() => undefined);
    return undefined;
  }
  return r.code === 0 ? readBundle(dir) : undefined;
}
