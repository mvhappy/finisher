// The CLI-home guard's Windows path forms (`cli-paths.ts` module docs, point 2; #228): where a
// rooted path with no drive opens, the refused spellings, and a Glob pattern's root as written.
import { type PlatformPath, win32 } from "node:path";
import type { PathEnv } from "./cli-kernel.ts";

/**
 * Windows: the drive (`C:`) or share (`\\srv\share`) of the CLI's cwd when `o` is rooted with no
 * drive (`\x`, `/`), where the kernel opens it in the CLI, not on finisherd's drive (#228: `/` from
 * a workspace on `C:` was judged on `D:\` in CI); undefined where `o` is not so rooted; **null**
 * where the cwd has neither (a `\\?\` or `\\.\` cwd): unknown, so `spell` refuses it.
 */
export function cwdDevice(o: string, cwd: string, env: { readonly platform: NodeJS.Platform; readonly path: PlatformPath }): string | null | undefined {
  if (env.platform !== "win32" || !/^[\\/](?![\\/])/.test(o)) return undefined;
  const device = env.path.parse(cwd).root.replace(/[\\/]+$/, "");
  return /^(?:[A-Za-z]:|[\\/]{2}(?![?.](?:[\\/]|$))[^\\/]+[\\/]+[^\\/]+)$/.test(device) ? device : null;
}

/**
 * Windows: `text` (trimmed, `~` expanded) on the drive or share `cliResolve` opens it on (`q7`'s
 * `/x/`, `cwdDevice`), its `..` kept for the kernel's walk; elsewhere, or with no device, as written.
 */
export function onCliDevice(text: string, cwd: string, env: PathEnv): string {
  if (env.platform !== "win32") return text;
  if (/^\/[a-z]\//i.test(text)) return `${text[1]!.toUpperCase()}:${text.slice(2).replaceAll("/", "\\")}`;
  const device = cwdDevice(text, cwd, env);
  return typeof device === "string" ? `${device}\\${text.slice(1)}` : text;
}

/**
 * A Windows spelling refused outright (module docs, point 2): UNC/device, drive-relative, trailing
 * dot or space, streams, 8.3 names (a dot-free name, `~`, digits, an extension of up to 3), and
 * the NT object namespace (#228): a `?` or `*` in a component (`\??\…`, `\GLOBAL??\…`; Claude
 * Code's own device-prefix test reads `\??\` as one) and the roots `\Device\`, `\GLOBALROOT\`,
 * `\DosDevices\`. A Glob pattern's wildcards never reach this: only its root is spelled.
 */
export function windowsRefused(trimmed: string): boolean {
  if (/^[\\/]{2}/.test(trimmed) || /^[A-Za-z]:(?![\\/])/.test(trimmed)) return true;
  if (trimmed.slice(/^[A-Za-z]:/.test(trimmed) ? 2 : 0).includes(":")) return true;
  if (/[?*]/.test(trimmed) || /^[\\/](?:device|global\?\?|globalroot|dosdevices)(?:[\\/]|$)/i.test(trimmed)) return true;
  return trimmed.split(/[\\/]+/).some((c) => (c !== "." && c !== ".." && /[. ]$/.test(c)) || /^[^.]*~\d+(?:\.[^.]{0,3})?$/.test(c));
}

/**
 * Windows: Claude Code's Glob search root for a pattern `win32.isAbsolute` accepts as written
 * (#228; 2.1.327's `V6r`, 2.1.336's `wls`, then its path helper on the result): with no wildcard
 * (`[*?[{]`), the pattern's `dirname`; else its text up to the last separator before the first
 * wildcard, that separator dropped (`/` where that leaves nothing, `X:\` for a bare `X:`). So
 * `/d/*.txt` searches `/d`, which is `\d` on the cwd's drive, never the `/x/` shorthand's `D:\`
 * (that needs the separator). Undefined for any other pattern (the CLI searches it below `path`).
 */
export function winGlobBase(pattern: string): string | undefined {
  if (!win32.isAbsolute(pattern)) return undefined;
  const at = pattern.search(/[*?[{]/);
  if (at < 0) return win32.dirname(pattern);
  const head = pattern.slice(0, at);
  const cut = Math.max(head.lastIndexOf("/"), head.lastIndexOf("\\"));
  if (cut < 0) return undefined;
  const base = head.slice(0, cut);
  if (base === "" && cut === 0) return "/";
  return /^[A-Za-z]:$/.test(base) ? `${base}\\` : base;
}

/**
 * Windows: a relative pattern's root in its own spelling: its text up to the separator before its
 * first wildcard segment (with none, its `dirname`'s), never re-joined, so `P` reads it as it
 * reads the whole pattern. (An absolute pattern's is `winGlobBase`.)
 */
export function winLiteral(t: string, first: number): string {
  if (first < 0) {
    // `/d/` is `P`'s `D:\`, its own `dirname`; `\` and `/` are theirs too.
    if (/^\/[a-z]\/+$/i.test(t) || /^[\\/]+$/.test(t)) return t;
    const s = t.replace(/[\\/]+$/, "");
    if (/^[A-Za-z]:$/.test(s)) return t;
    return s.slice(0, Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\")) + 1);
  }
  let cut = /^[\\/]*/.exec(t)![0].length;
  for (const m of t.slice(cut).matchAll(/([^\\/]+)([\\/]+|$)/g)) {
    if (/[*?[\]{}]/.test(m[1]!) || m[2] === "") break;
    cut += m[0].length;
  }
  return t.slice(0, cut);
}
