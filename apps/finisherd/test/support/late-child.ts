// A fake sandboxed child whose exit comes before its last output (#1021): `exited` settles, and
// only on a later macrotask does stdout deliver its last line and end. Under load a real child
// does the same: the process is gone while what it wrote is still in the pipe.
import { PassThrough } from "node:stream";
import type { ChildExit, SandboxedChild } from "../../src/sandbox/launch.ts";

export interface LateChild {
  readonly child: SandboxedChild;
  /** Each line the parent writes to stdin. */
  readonly lines: string[];
  /** Writes a line to stdout now. */
  say(line: string): void;
  /** Settles `exited` with `code`, then, once `later` runs, writes `last` and ends stdout. */
  exitThenSay(last: string, code?: number): void;
}

/** `onLine` sees each stdin line; `later` schedules the output after the exit (default the next macrotask). */
export function lateChild(onLine: (line: string, c: LateChild) => void = () => {}, later: (f: () => void) => void = (f) => setImmediate(f)): LateChild {
  const stdin = new PassThrough();
  const stdout = new PassThrough();
  const stderr = new PassThrough();
  let exit!: (e: ChildExit) => void;
  const exited = new Promise<ChildExit>((r) => (exit = r));
  const lines: string[] = [];
  const c: LateChild = {
    child: { pid: 0, stdin, stdout, stderr, exited, kill: () => {} },
    lines,
    say: (line) => void stdout.write(`${line}\n`),
    exitThenSay: (last, code = 0) => {
      exit({ code, signal: null });
      later(() => {
        stdout.end(`${last}\n`);
        stderr.end();
      });
    },
  };
  let buf = "";
  stdin.on("data", (b: Buffer) => {
    buf += String(b);
    for (let i = buf.indexOf("\n"); i >= 0; i = buf.indexOf("\n")) {
      const line = buf.slice(0, i);
      buf = buf.slice(i + 1);
      lines.push(line);
      onLine(line, c);
    }
  });
  return c;
}
