// What a Codex process reads of its install (#874: the user's own Codex, `locate.ts`). npm's
// platform package lays the binary out as `vendor/<target triple>/bin/codex[.exe]`, with the
// `rg` Codex looks for in `vendor/<target triple>/codex-path/`: the triple's folder is granted.
// Any other binary is granted as the one file it is (its folder may be `/usr/local/bin`, the
// home or a temp root), except a `FIN_CODEX_BIN` stand-in (test-hooks builds), whose folder holds
// its sidecar (`fake-codex.json`). Never a filesystem root, the home or a temp root.
import { homedir, tmpdir } from "node:os";
import { posix, win32 } from "node:path";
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
  const broad = p.parse(dir).root === dir || guarded.some((g) => holds(dir, g));
  return [broad ? real : dir];
}
