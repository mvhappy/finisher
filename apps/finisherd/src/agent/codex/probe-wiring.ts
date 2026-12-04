// The server's Codex capability probe (#834, #874): one run per binary, mode and version at a time
// (`sharedCodexProbe`), for planning's seed and a session's open alike. Both hand it the version
// detection read (review of e1c555581): a probe defaults to the pin's version, so a newer CLI would
// be probed as the pin (refused at `initialize`), or a cached pin result handed to `codexLaunch`,
// which refuses a probe of another version than the running one.
import { Effect } from "effect";
import type { FinError } from "@finisher/contracts";
import type { CliSearch } from "../cli/locate.ts";
import type { SessionSandboxDeps } from "../sandbox.ts";
import { detectCodex } from "./detect.ts";
import { codexLaunchGuard } from "./host.ts";
import type { CodexMode } from "./launch.ts";
import { type CodexProbeRun, probeCodex, sharedCodexProbe } from "./probe.ts";

export interface CodexProbeWiringDeps {
  readonly sandbox: SessionSandboxDeps;
  readonly search: CliSearch;
  /** The sessions' mode, read at each seed (AM-1). */
  readonly mode: () => CodexMode;
  /** The probe (default `probeCodex`; tests). */
  readonly run?: typeof probeCodex;
  /** Detection (default `detectCodex`; tests). */
  readonly detect?: typeof detectCodex;
}

/** The shared probe and planning's seed (module docs). */
export function codexProbeWiring(d: CodexProbeWiringDeps): { probe: CodexProbeRun; seed: Effect.Effect<void, FinError> } {
  const run = d.run ?? probeCodex;
  const detect = d.detect ?? detectCodex;
  const os = d.sandbox.platform ?? process.platform;
  const probe = sharedCodexProbe((binary, mode, version, guard) => run({ sandbox: d.sandbox, binary, os, mode, ...(version === undefined ? {} : { version }), ...(guard === undefined ? {} : { guard }) }));
  const seed = Effect.gen(function* () {
    const found = yield* detect({ sandbox: d.sandbox, search: d.search });
    yield* probe(found.real ?? found.path, d.mode(), found.version, codexLaunchGuard(found, os, { starts: false }));
  });
  return { probe, seed };
}
