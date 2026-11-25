// What the `fin` tool hands the model names no host path (#212; arch §21.1 `scrubbed`), as a
// hook's notice (`hooks/engine.ts` `#scrub`): `fin`'s stderr tail, the text it printed when it
// failed, and its error document's words and path values. The session's folders become what the
// model works with: the workspace (`fin`'s working directory) relative to it, the project folder
// `${project}`; then the home goes whole (`stripRoots`), and every other absolute path, a quoted
// one with spaces too (`stripDelimitedPaths`), and a Windows one's rest after a space, is `<path>`. The error's code, class and the
// details' machine words (`reason`, `field`, `kind`, `code`) are kept as `fin` wrote them.
// A successful answer is not touched: what `fin` reports there (a media path, a workspace file)
// is what the model asked for.
import { realpath } from "node:fs/promises";
import { homedir } from "node:os";
import { PORTABLE_PROJECT } from "@finisher/contracts";
import { rebase, stripDelimitedPaths, stripRoots } from "../../plugins/scrub.ts";

/** The folders the scrub knows: the session's workspace and its project's (each as given and resolved). */
export interface ScrubRoots {
  readonly workspace: readonly string[];
  readonly project: readonly string[];
  /** Folders that go whole as `<path>` (the home). */
  readonly other: readonly string[];
}

/** Keys of an error's details whose values are machine words, never scrubbed. */
const KEPT = new Set(["code", "reason", "field", "kind", "class"]);

/** The text scrub for `roots` (module docs); `platform` decides separators and case as the paths' host would. */
export function finScrubber(roots: ScrubRoots, platform: NodeJS.Platform = process.platform): (t: string) => string {
  // Longest first: the workspace lies in the project folder.
  const rebases = [...roots.workspace.map((d) => [d, "."] as const), ...roots.project.map((d) => [d, PORTABLE_PROJECT] as const)].sort(([a], [b]) => b.length - a.length);
  return (t) => {
    let out = t;
    for (const [d, as] of rebases) out = rebase(out, d, as, platform);
    // A Windows path's rest after a space (`C:\Users\Jane Doe\x`): a run with a `\` right after a
    // `<path>` is more of it (prose has no `\`). A `/` run is left (`<path> Project/a.mov`, the
    // residual hook notices have too).
    return stripRoots(stripDelimitedPaths(out), roots.other).replace(/<path>(?: +[^\s"'`]*\\[^\s"'`]*)+/g, "<path>");
  };
}

/** `workspace` and `project` as given and resolved, and the home: what `finScrubber` takes for a call. */
export async function scrubRoots(workspace: string, project: string | undefined): Promise<ScrubRoots> {
  const both = async (d: string | undefined): Promise<string[]> => {
    if (d === undefined) return [];
    const real = await realpath(d).catch(() => d);
    return real === d ? [d] : [d, real];
  };
  return { workspace: await both(workspace), project: await both(project), other: [homedir()] };
}

const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

function scrubValue(v: unknown, scrub: (t: string) => string, key?: string): unknown {
  if (typeof v === "string") return key !== undefined && KEPT.has(key) ? v : scrub(v);
  if (Array.isArray(v)) return v.map((x) => scrubValue(x, scrub));
  if (isObject(v)) return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, scrubValue(x, scrub, k)]));
  return v;
}

/**
 * `stdout` as the model may see it: `fin`'s error document (`{error: {code, message, details,
 * fix?, class?}}`, spec §19) with its message, fix, hint and details values scrubbed (its code,
 * class and the details' machine words kept), the text a failed `fin` printed scrubbed, anything
 * else as is.
 */
export function scrubFinStdout(stdout: unknown, failed: boolean, scrub: (t: string) => string): unknown {
  if (typeof stdout === "string") return failed ? scrub(stdout) : stdout;
  if (!isObject(stdout) || !isObject(stdout["error"])) return stdout;
  const error = Object.fromEntries(Object.entries(stdout["error"]).map(([k, v]) => [k, k === "code" || k === "class" ? v : scrubValue(v, scrub)]));
  return { ...stdout, error };
}

/**
 * The last `max` bytes of `held` (stderr's end, `cut` when its start was dropped) scrubbed: the
 * scrub runs before the cut, and a run left at the start of a cut tail that holds a separator
 * (the end of a path whose start was dropped) is `…`.
 */
export function scrubTail(held: Buffer, cut: boolean, max: number, scrub: (t: string) => string): string {
  const whole = Buffer.from(scrub(held.toString("utf8")), "utf8");
  const tail = whole.subarray(Math.max(0, whole.length - max)).toString("utf8").replace(/^�+/, "");
  return cut || whole.length > max ? tail.replace(/^[^\s]*[\\/][^\s]*/, "…") : tail;
}
