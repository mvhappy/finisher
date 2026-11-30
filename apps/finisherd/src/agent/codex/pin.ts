// The Codex version Finisher is tested with (sub-project 7E plan Decision 1, as #874 amended it,
// owner decision A of 2026-11-29; spec 7 §4.6).
//
// Finisher runs the user's own `codex` (`locate.ts`), and bundles none: the pin
// (`vendor/codex/pin.json`, its schema and feature list under `vendor/codex/<version>/`) is the
// **drift reference**. Detection diffs the user's Codex's own protocol schema with the pinned one
// (`drift.ts`, judge decisions of 2026-11-30: identical runs, additive runs with an
// `untestedVersion` notice naming what was added, an approval or sandbox change, a removal or no
// schema is refused), and the CI gates check Finisher's own code against it
// (`scripts/check-codex-protocol.mjs`, `scripts/check-codex-pin.mjs`). The pinned binary itself is
// a dev/CI tool (`pnpm codex:pin`).
//
// `FIN_CODEX_BIN` (absolute) replaces the search **only in a `test-hooks` build of fin-node** (so
// `fake-codex` or a fetched real binary can stand in); a release build never reads it. That rests
// on fin-node's own `testHooks`, and fin-node loads its native binding from `FIN_NODE_BINARY_DIR`
// in any build (Gitea issue #36).
import { existsSync, readFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { testHooks } from "@finisher/fin-node";
import { finError } from "../../errors.ts";

export interface PinDeps {
  readonly env: Readonly<Record<string, string | undefined>>;
  /** Whether fin-node is a `test-hooks` build. */
  readonly testHooks: boolean;
  /** The pinned version (`vendor/codex/pin.json`). */
  readonly version: string;
  readonly exists: (path: string) => boolean;
}

const TARGETS = new Set(["linux-x64", "linux-arm64", "darwin-x64", "darwin-arm64", "win32-x64", "win32-arm64"]);

/** The npm suffix of a platform's package (`linux-x64`), or `undefined` where Codex has none. */
export function codexTarget(platform: string, arch: string): string | undefined {
  const t = `${platform}-${arch}`;
  return TARGETS.has(t) ? t : undefined;
}

const REPO = fileURLToPath(new URL("../../../../../", import.meta.url));

/** The pinned version, read from the committed `vendor/codex/pin.json`. */
export function pinnedCodexVersion(): string {
  return (JSON.parse(readFileSync(join(REPO, "vendor/codex/pin.json"), "utf8")) as { version: string }).version;
}

export function defaultPinDeps(): PinDeps {
  return { env: process.env, testHooks: testHooks !== undefined, version: pinnedCodexVersion(), exists: existsSync };
}

const badDevBinary = (why: string) => finError("PROVIDER_UNAVAILABLE", `Codex cannot be used: ${why}`, { harness: "codex", provider: "codex", reason: "devBinary" }, "set FIN_CODEX_BIN to an absolute path that exists, or unset it");

/**
 * `FIN_CODEX_BIN` in a `test-hooks` build (module docs), else `undefined` (the user's Codex is
 * searched for). Throws `PROVIDER_UNAVAILABLE {reason: devBinary}` for a relative or missing one.
 */
export function devCodexBinary(deps: PinDeps = defaultPinDeps()): string | undefined {
  const override = deps.testHooks ? deps.env.FIN_CODEX_BIN : undefined;
  if (override === undefined || override === "") return undefined;
  if (!isAbsolute(override)) throw badDevBinary(`FIN_CODEX_BIN must be an absolute path, not ${override}`);
  if (!deps.exists(override)) throw badDevBinary(`FIN_CODEX_BIN names ${override}, which does not exist`);
  return override;
}
