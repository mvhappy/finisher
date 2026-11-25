// What the `fin` tool hands the model names no host path (#212; arch §21.1 `scrubbed`), as a
// hook's notice (`hooks/engine.ts` `#scrub`): `fin`'s stderr tail, and all a failed `fin`
// printed (its error document, any other JSON, its text). The session's folders become paths the
// model can pass back: the workspace (`fin`'s working directory) relative to it, the project
// folder too when the workspace lies in it (`../../media/a.mov`; else it goes whole). Server
// data, its endpoint and the home go whole (`stripRoots`); every other absolute path, a quoted
// one with spaces (`stripDelimitedPaths`) and a Windows one's rest after a space too, is
// `<path>`. Only the error's top-level `code` and `class` are kept as `fin` wrote them: a
// details `reason` can be free text naming a file. A successful answer is not touched: what
// `fin` reports there (a media path, a workspace file) is what the model asked for.
import { realpath } from "node:fs/promises";
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import { rebase, stripDelimitedPaths, stripRoots } from "../../plugins/scrub.ts";

/** The folders the scrub knows: each folder with what it becomes, and the folders that go whole as `<path>`. */
export interface ScrubRoots {
  readonly rebases: ReadonlyArray<readonly [dir: string, as: string]>;
  readonly other: readonly string[];
}

/**
 * The session's folders as the model can use them (`rebase`): the workspace as `.`, the project
 * folder relative to the workspace when the workspace lies in it (`../..`), else in `whole`.
 */
export function sessionRebases(workspace: string, project: string | undefined, platform: NodeJS.Platform = process.platform): { rebases: Array<[string, string]>; whole: string[] } {
  if (project === undefined) return { rebases: [[workspace, "."]], whole: [] };
  const path = platform === "win32" ? win32 : posix;
  const up = path.relative(workspace, project);
  return /^\.\.(?:[\\/]\.\.)*$/.test(up) ? { rebases: [[workspace, "."], [project, up]], whole: [] } : { rebases: [[workspace, "."]], whole: [project] };
}

/** The text scrub for `roots` (module docs); `platform` decides separators and case as the paths' host would. */
export function finScrubber(roots: ScrubRoots, platform: NodeJS.Platform = process.platform): (t: string) => string {
  // Longest first: the workspace lies in the project folder.
  const rebases = [...roots.rebases].sort(([a], [b]) => b.length - a.length);
  return (t) => {
    let out = t;
    for (const [d, as] of rebases) out = rebase(out, d, as, platform);
    // A Windows path's rest after a space (`C:\Users\Jane Doe\x`): a run with a `\` right after a
    // `<path>` is more of it (prose has no `\`). A `/` run is left (`<path> Project/a.mov`, the
    // residual hook notices have too).
    return stripRoots(stripDelimitedPaths(out), roots.other).replace(/<path>(?: +[^\s"'`]*\\[^\s"'`]*)+/g, "<path>");
  };
}

/** What `finScrubber` takes for a call: the session's folders and server data as given and resolved, the server's endpoint and the home. */
export async function scrubRoots(workspace: string, project: string | undefined, server: { readonly data?: string; readonly endpoint?: string } = {}): Promise<ScrubRoots> {
  const real = (d: string) => realpath(d).catch(() => d);
  const given = sessionRebases(workspace, project);
  const resolved = sessionRebases(await real(workspace), project === undefined ? undefined : await real(project));
  const data = server.data === undefined ? [] : [server.data, await real(server.data)];
  // A socket's path (a Windows pipe name is no folder: `stripPaths` takes it).
  const endpoint = server.endpoint !== undefined && posix.isAbsolute(server.endpoint) ? [server.endpoint] : [];
  return { rebases: [...given.rebases, ...resolved.rebases], other: [...new Set([...given.whole, ...resolved.whole, ...data, ...endpoint, homedir()])] };
}

const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** `v` with every string scrubbed, object keys too. */
function scrubValue(v: unknown, scrub: (t: string) => string): unknown {
  if (typeof v === "string") return scrub(v);
  if (Array.isArray(v)) return v.map((x) => scrubValue(x, scrub));
  if (isObject(v)) return Object.fromEntries(Object.entries(v).map(([k, x]) => [scrub(k), scrubValue(x, scrub)]));
  return v;
}

/**
 * `stdout` as the model may see it: `fin`'s error document (`{error: {code, message, details,
 * fix?, class?}}`, spec §19) with everything but its `code` and `class` scrubbed, all else a
 * failed `fin` printed scrubbed, a successful answer as is.
 */
export function scrubFinStdout(stdout: unknown, failed: boolean, scrub: (t: string) => string): unknown {
  if (isObject(stdout) && isObject(stdout["error"])) {
    const { error, ...rest } = stdout;
    const scrubbed = Object.fromEntries(Object.entries(error).map(([k, v]) => [k, k === "code" || k === "class" ? v : scrubValue(v, scrub)]));
    return { ...(scrubValue(rest, scrub) as object), error: scrubbed };
  }
  return failed ? scrubValue(stdout, scrub) : stdout;
}

/**
 * The last `max` bytes of `held` (stderr's end, `cut` when its start was dropped) scrubbed: the
 * scrub runs before the cut, and a cut tail starts after its first line break (that line's start,
 * a path's included, is gone), `…` standing for what was dropped; a tail with no line break loses
 * a first run that holds a separator.
 */
export function scrubTail(held: Buffer, cut: boolean, max: number, scrub: (t: string) => string): string {
  const whole = Buffer.from(scrub(held.toString("utf8")), "utf8");
  const tail = whole.subarray(Math.max(0, whole.length - max)).toString("utf8").replace(/^\uFFFD+/, "");
  if (!cut && whole.length <= max) return tail;
  const nl = tail.indexOf("\n");
  return nl >= 0 ? `…${tail.slice(nl)}` : tail.replace(/^[^\s]*[\\/][^\s]*/, "…");
}
