// The environment a session sandbox's process starts with (`sandbox.ts`'s spawn): the sandbox's
// own, the process's names, a CLI process's home names and, for a host sandbox's Codex (the
// probe), its throwaway Codex home (#831; on Windows the only home Codex reads there, #861),
// checked against the environment contract (`assertSessionEnv`) before anything starts. Split
// out of the spawn so a test runs it for a simulated Windows host, whose paths the real file
// system of another OS cannot hold (`SpawnHomeFs`).
import { mkdir, realpath } from "node:fs/promises";
import { posix, win32 } from "node:path";
import type { Harness } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { assertSessionEnv, harnessExtra } from "./sandbox-env.ts";

/** What the throwaway Codex home is made and resolved with (default the real file system). */
export interface SpawnHomeFs {
  readonly mkdir: (p: string) => Promise<unknown>;
  readonly realpath: (p: string) => Promise<string>;
}

const NODE_FS: SpawnHomeFs = { mkdir: (p) => mkdir(p, { recursive: true, mode: 0o700 }), realpath: (p) => realpath(p) };

export interface SpawnEnvOptions {
  readonly platform: NodeJS.Platform;
  /** The process's own names (`SpawnOptions.env`, checked by the caller with `assertSpawnEnv`). */
  readonly add?: Readonly<Record<string, string>>;
  /** A CLI process's home names (`cliEnv`, with the chosen `CODEX_HOME`). */
  readonly cli?: Readonly<Record<string, string>>;
  /** `SpawnOptions.codexHome === "throwaway"`: a host sandbox's Codex on its own throwaway home. */
  readonly throwaway?: boolean;
}

/**
 * The environment the process starts with (module docs). A throwaway Codex home is
 * `<HOME>/.codex` (the host directory's `tmp/home`), made, and named resolved (the OS realpath:
 * the string Codex answers in `initialize.codexHome`, `probeHomeSpellings`); only a Codex
 * process of a host sandbox without a CLI home has one.
 */
export async function spawnEnv(env: Readonly<Record<string, string>>, b: { readonly id: string; readonly harness: Harness; readonly host?: boolean }, o: SpawnEnvOptions, fs: SpawnHomeFs = NODE_FS): Promise<Readonly<Record<string, string>>> {
  let codexHome: { written: string; canonical: string } | undefined;
  if (o.throwaway === true) {
    if (b.host !== true || b.harness !== "codex" || o.cli !== undefined) throw finError("USAGE", "only a Codex process of a host sandbox runs on its own Codex home", { sessionId: b.id, reason: "codexHome" });
    const written = (o.platform === "win32" ? win32 : posix).join(env.HOME ?? "", ".codex");
    await fs.mkdir(written);
    codexHome = { written, canonical: await fs.realpath(written) };
  }
  if (o.add === undefined && o.cli === undefined && codexHome === undefined) return env;
  const childEnv = { ...env, ...o.add, ...o.cli, ...(codexHome === undefined ? {} : { CODEX_HOME: codexHome.canonical }) };
  assertSessionEnv(childEnv, { id: b.id, harness: b.harness }, { expect: env, extra: harnessExtra(b.harness), ...(b.host === undefined ? {} : { host: b.host }), platform: o.platform, ...(o.cli === undefined ? {} : { cli: o.cli }), ...(codexHome === undefined ? {} : { hostCodexHome: codexHome }) });
  return childEnv;
}
