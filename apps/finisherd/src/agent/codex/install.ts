// What a Codex process reads of its install (#874: the user's own Codex, `locate.ts`). npm's
// platform package lays the binary out as `vendor/<target triple>/bin/codex[.exe]`, with the
// `rg` Codex looks for in `vendor/<target triple>/codex-path/`: the triple's folder is granted.
// Any other binary is granted as the one file it is (its folder may be `/usr/local/bin`, the
// home or a temp root), except a `FIN_CODEX_BIN` stand-in (test-hooks builds), whose folder holds
// its sidecar (`fake-codex.json`). Never a filesystem root, the home or a temp root, and never a
// folder inside the Codex home (`~/.codex`, a path the agent profile denies): Codex's standalone
// installer keeps its release there (`~/.codex/packages/standalone/releases/<release>/bin/codex`),
// and the profile grants such a binary as the one file it is, nothing else of the home (#874).
// Where the profile refuses even that (Windows, or a binary inside another denied path), the
// spawn's refusal is `PROVIDER_UNAVAILABLE {reason: binaryDenied, at}` (`binaryDeniedRefusal`).
import type { FinError } from "@finisher/contracts";
import { homedir, tmpdir } from "node:os";
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { under } from "./host-resolve.ts";
import { devCodexBinary } from "./pin.ts";

/** Whether a `FIN_CODEX_BIN` stand-in is in use (test-hooks builds; a bad one is none here, detection refuses it). */
function devBinaryInUse(): boolean {
  try {
    return devCodexBinary() !== undefined;
  } catch {
    return false;
  }
}

/** The read roots of the Codex at `real` (resolved): the layout's triple folder, else the file itself. */
export function codexInstallRead(real: string, platform: NodeJS.Platform = process.platform, o: { dev?: boolean; home?: string } = {}): string[] {
  const p = platform === "win32" ? win32 : posix;
  const fold = (s: string) => (platform === "win32" || platform === "darwin" ? s.toLowerCase() : s);
  const bin = p.dirname(real);
  const triple = p.dirname(bin);
  const layout = fold(p.basename(bin)) === "bin" && fold(p.basename(p.dirname(triple))) === "vendor" && /^[a-z0-9_]+-[a-z0-9_-]+$/i.test(p.basename(triple));
  const dir = layout ? triple : (o.dev ?? devBinaryInUse()) ? bin : undefined;
  if (dir === undefined) return [real];
  const guarded = [o.home ?? homedir(), tmpdir(), ...(platform === "win32" ? [] : ["/tmp", "/var/tmp", "/private/tmp"])].filter((g) => g !== "" && p.isAbsolute(g));
  const holds = (a: string, b: string) => {
    const [x, y] = [fold(p.normalize(a)), fold(p.normalize(b))];
    return x === y || y.startsWith(x.endsWith(p.sep) ? x : x + p.sep);
  };
  const codexHome = p.join(o.home ?? homedir(), ".codex");
  const broad = p.parse(dir).root === dir || guarded.some((g) => holds(dir, g)) || (p.isAbsolute(codexHome) && holds(codexHome, dir));
  return [broad ? real : dir];
}

/**
 * The grant and denied root of a spawn the agent profile refused because a grant lies in a path it
 * denies (`SANDBOX_UNAVAILABLE`, `need: "<field>: <grant> is inside the denied path <root>"`), when
 * that grant is `held` itself or a folder holding it, compared component by component
 * (`host-resolve.ts` `under`); else `undefined`. One matcher for both refusals of a Codex spawn:
 * its binary's (`binaryDeniedRefusal`, #874) and its code-mode host's (`host.ts`
 * `hostDeniedRefusal`, #831).
 */
export function deniedGrantHolding(e: FinError, held: string, platform: NodeJS.Platform = /^[a-z]:\\/i.test(held) ? "win32" : "linux"): { readonly grant: string; readonly root: string } | undefined {
  const need = String((e.details as { need?: unknown } | null)?.need ?? "");
  const m = /^[A-Za-z ]+: (.+) is inside the denied path (.+)$/.exec(need);
  if (e.code !== "SANDBOX_UNAVAILABLE" || m === null) return undefined;
  const [, grant = "", root = ""] = m;
  return under(held, grant, platform) ? { grant, root } : undefined;
}

/**
 * A spawn the agent profile refused because the Codex binary's grant lies in a path it denies
 * (`deniedGrantHolding`), where the grant is `real` itself (the binary, resolved from `path`) or
 * the npm layout's triple folder holding it (`codexInstallRead`), as the refusal it is:
 * `PROVIDER_UNAVAILABLE {reason: binaryDenied, at}`; any other error as it is. The code-mode
 * host's twin is `codeModeHostDenied` (#831).
 */
export function binaryDeniedRefusal(e: FinError, real: string, path: string = real, platform?: NodeJS.Platform): FinError {
  const d = deniedGrantHolding(e, real, platform);
  if (d === undefined) return e;
  return finError(
    "PROVIDER_UNAVAILABLE",
    `Codex's binary ${path} lies in ${d.grant}, inside ${d.root}, which a Codex sandbox never reads`,
    { harness: "codex", reason: "binaryDenied", at: path },
    `install Codex outside ${d.root} (\`npm install -g @openai/codex\` or \`brew install codex\`), or set agents.codex.path in settings.json to a copy outside it; then try again`,
  );
}
