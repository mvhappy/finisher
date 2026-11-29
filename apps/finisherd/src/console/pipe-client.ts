// Electron's main process loads it, and fin-node's napi on Windows (arch §24 (c)): Node 24.22 APIs.
// The console's end of finisherd's named pipe on Windows (CTRL-2). Node's `net.connect` opens a
// pipe at the default `SecurityImpersonation` level, so a process squatting the pipe's name
// could act as the owner before the handshake refuses it. On win32 the console opens it
// through fin-node's `PipeClient` instead (`CreateFileW` with `SECURITY_SQOS_PRESENT |
// SECURITY_IDENTIFICATION`, as `fin` does since 5A Task 11), wrapped as a `Duplex` so the
// NDJSON client reads and writes it as it does a socket. Elsewhere, and for TCP, `node:net`.
import { Duplex } from "node:stream";

/** What the native client offers (`@finisher/fin-node` `PipeClient`; tests pass a fake). */
export interface NativePipe {
  read(): Promise<Buffer | null>;
  write(data: Uint8Array): Promise<void>;
  close(): void;
}

/** Whether `path` is opened natively: a Windows named pipe (`\\.\pipe\…`) on win32. */
export function usesNativePipe(path: string | { readonly host: string; readonly port: number }, platform: NodeJS.Platform = process.platform): path is string {
  return platform === "win32" && typeof path === "string" && /^\\\\[.?]\\pipe\\/i.test(path);
}

/**
 * `pipe` as a stream: one read outstanding at a time while the reader wants more; the end of
 * the server's stream ends both sides (no half-open pipe), then `close`.
 */
export function pipeDuplex(pipe: NativePipe): Duplex {
  let reading = false;
  let done = false;
  const pump = (d: Duplex) => {
    if (reading || done) return;
    reading = true;
    pipe.read().then(
      (chunk) => {
        reading = false;
        if (chunk === null) {
          done = true;
          d.push(null);
        } else if (d.push(chunk)) pump(d);
      },
      (e: unknown) => d.destroy(e instanceof Error ? e : new Error(String(e))),
    );
  };
  const d: Duplex = new Duplex({
    allowHalfOpen: false,
    read() {
      pump(d);
    },
    write(chunk: Buffer, _enc, cb) {
      pipe.write(chunk).then(() => cb(), (e: unknown) => cb(e instanceof Error ? e : new Error(String(e))));
    },
    final(cb) {
      pipe.close();
      cb();
    },
    destroy(err, cb) {
      done = true;
      pipe.close();
      cb(err);
    },
  });
  return d;
}

/** Opens `path` with fin-node's `PipeClient` (win32 only: elsewhere it throws `PIPE_UNSUPPORTED`). */
export async function openNativePipe(path: string): Promise<Duplex> {
  const { PipeClient } = await import("@finisher/fin-node");
  return pipeDuplex(new PipeClient(path));
}
