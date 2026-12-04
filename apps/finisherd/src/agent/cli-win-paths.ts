// The CLI-home guard's Windows path forms (`cli-paths.ts` module docs, point 2; #228): where a
// rooted path with no drive opens, the refused spellings, and a Glob pattern's root as written.
import type { PlatformPath } from "node:path";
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

/** A Windows spelling refused outright (module docs, point 2): UNC/device, drive-relative, trailing dot or space, streams, 8.3 names. */
export function windowsRefused(trimmed: string): boolean {
  if (/^[\\/]{2}/.test(trimmed) || /^[A-Za-z]:(?![\\/])/.test(trimmed)) return true;
  if (trimmed.slice(/^[A-Za-z]:/.test(trimmed) ? 2 : 0).includes(":")) return true;
  return trimmed.split(/[\\/]+/).some((c) => (c !== "." && c !== ".." && /[. ]$/.test(c)) || /~\d/.test(c));
}

/**
 * Windows: a pattern's root in its own spelling (#228): its text up to the separator before its
 * first wildcard segment (with none, its `dirname`'s), never re-joined, so `P` reads it as it
 * reads the whole pattern: `/d/*.txt` searches `D:\` (the `/x/` shorthand), `\d\docs\*` `C:\d\docs`
 * on a `C:` cwd, and `D:/*.txt` the root of `D:`.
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
