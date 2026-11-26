// The host-provided ONNX Runtime (8C Decision 12; Task 15): the folder
// `resources/native/onnxruntime/<platform>/` that `scripts/fetch-onnxruntime.mjs` places (the
// library, its notices and `onnxruntime.json` {version, apiVersion, platform, lib, sha256}). An
// analyze job of a plugin whose manifest declares `models` gets it read-only as the handle
// `runtime:onnxruntime`. An installed build trusts only its packaged `resources/`; a development
// checkout (or a test-hooks build) may name another with `FIN_RESOURCES_DIR` (absolute), as
// `agent/codex/pin.ts` does. The library's SHA-256 is checked against its `onnxruntime.json`
// once per file identity (size, mtime, inode). Absent or mismatched: `PLUGIN_RUNTIME_UNAVAILABLE
// {runtime: onnxruntime, reason: notBundled | hash}`, and the job never starts.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { testHooks } from "@finisher/fin-node";
import { finError } from "../errors.ts";

/** The runtime an analyze job loads: its folder (the handle's root) and version. */
export interface OrtRuntime {
  readonly dir: string;
  readonly version: string;
}

export interface OrtDeps {
  readonly env: NodeJS.ProcessEnv;
  /** A development checkout or a test-hooks build: `FIN_RESOURCES_DIR` is honoured. */
  readonly dev: boolean;
  readonly resourcesDir: string;
  readonly platform: string;
  readonly arch: string;
}

const REPO = fileURLToPath(new URL("../../../../", import.meta.url));

export function defaultOrtDeps(): OrtDeps {
  return { env: process.env, dev: testHooks !== undefined || existsSync(join(REPO, ".git")), resourcesDir: join(REPO, "resources"), platform: process.platform, arch: process.arch };
}

const unavailable = (reason: "notBundled" | "hash", why: string): FinError =>
  finError("PLUGIN_RUNTIME_UNAVAILABLE", `ONNX Runtime is not usable on this server: ${why}`, { runtime: "onnxruntime", reason }, reason === "notBundled" ? "install a Finisher build that includes ONNX Runtime (a development checkout runs `node scripts/fetch-onnxruntime.mjs`)" : "reinstall Finisher: its ONNX Runtime library does not match its pin");

/** Library checks already made, by path and file identity. */
const checked = new Map<string, string>();

/** The runtime folder of this host, or why there is none. */
export function locateOrt(deps: OrtDeps = defaultOrtDeps()): OrtRuntime | FinError {
  let resources = deps.resourcesDir;
  const named = deps.dev ? deps.env.FIN_RESOURCES_DIR : undefined;
  if (named !== undefined && named !== "") {
    if (!isAbsolute(named)) return unavailable("notBundled", "FIN_RESOURCES_DIR is not an absolute path");
    resources = named;
  }
  const platform = `${deps.platform}-${deps.arch}`;
  const dir = join(resources, "native", "onnxruntime", platform);
  let meta: { version?: unknown; platform?: unknown; lib?: unknown; sha256?: unknown };
  try {
    meta = JSON.parse(readFileSync(join(dir, "onnxruntime.json"), "utf8")) as typeof meta;
  } catch {
    return unavailable("notBundled", `no ONNX Runtime for ${platform}`);
  }
  if (typeof meta.version !== "string" || meta.platform !== platform || typeof meta.lib !== "string" || meta.lib.includes("/") || meta.lib.includes("\\") || typeof meta.sha256 !== "string") {
    return unavailable("notBundled", `its description for ${platform} is malformed`);
  }
  const lib = join(dir, meta.lib);
  let id: string;
  try {
    const st = statSync(lib);
    id = `${st.size}:${st.mtimeMs}:${st.ino}:${meta.sha256}`;
  } catch {
    return unavailable("notBundled", `its library for ${platform} is missing`);
  }
  if (checked.get(lib) !== id) {
    const digest = createHash("sha256").update(readFileSync(lib)).digest("hex");
    if (digest !== meta.sha256) return unavailable("hash", "its library does not match its pinned SHA-256");
    checked.set(lib, id);
  }
  return { dir, version: meta.version };
}
