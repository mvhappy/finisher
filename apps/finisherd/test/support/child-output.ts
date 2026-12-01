// A started child's output and exit, each stream read to its end (#1021). A sandboxed child's
// `exited` settles at the process's exit, and a raw child's `exit` event can come before its pipes
// have been read: on a loaded host the parent reaches a child that is already gone, and what it
// wrote is still in its pipes. Output read only up to the exit then comes back short or empty.
import type { Readable } from "node:stream";

/** A stream's text to its end (`""` for a stream not given). */
export async function readAll(r: AsyncIterable<Buffer | string> | null | undefined): Promise<string> {
  let out = "";
  if (r === null || r === undefined) return out;
  for await (const c of r) out += String(c);
  return out;
}

/**
 * Ends stdin, then reads stdout and stderr to their end together with the exit (as
 * `agent/fake.ts` does).
 */
export async function collectOutput<E>(child: { readonly stdin?: { end(): unknown } | null; readonly stdout: Readable | null; readonly stderr: Readable | null }, exited: Promise<E>): Promise<{ exit: E; stdout: string; stderr: string }> {
  child.stdin?.end();
  const [stdout, stderr, exit] = await Promise.all([readAll(child.stdout), readAll(child.stderr), exited]);
  return { exit, stdout, stderr };
}
