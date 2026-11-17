// The native Windows pipe bindings: the listener (5A Task 11), `PipeServer` over
// crates/fin-node/src/pipe_server.rs, whose events cross as JSON that this file parses; and the
// console's client end (CTRL-2), `PipeClient` over crates/fin-node/src/pipe_client.rs.
import { call, native, sync } from "./native.js";

/**
 * finisherd's native Windows named-pipe listener (5A Task 11); see `pipe.d.ts`. Native
 * failures carry their code (`PIPE_SQUATTED`, `ERROR_BROKEN_PIPE`, …).
 */
export class PipeServer {
  #native;
  constructor(name, options) {
    this.#native = sync(() => new native.PipeServer(name, options));
  }
  get userSid() {
    return this.#native.userSid;
  }
  onEvent(callback) {
    this.#native.onEvent((json) => callback(JSON.parse(json)));
  }
  read(id) {
    return call(this.#native.read(id));
  }
  write(id, data) {
    return call(this.#native.write(id, data));
  }
  close(id) {
    this.#native.close(id);
  }
  allow(sid) {
    sync(() => this.#native.allow(sid));
  }
  shutdown() {
    this.#native.shutdown();
  }
}

/**
 * The client end of finisherd's pipe, opened at `SECURITY_IDENTIFICATION` (CTRL-2); see
 * `pipe.d.ts`. Native failures carry their code (`PIPE_NOT_FOUND`, `PIPE_BUSY`, …).
 */
export class PipeClient {
  #native;
  constructor(path, waitMs) {
    this.#native = sync(() => new native.PipeClient(path, waitMs));
  }
  read() {
    return call(this.#native.read());
  }
  write(data) {
    return call(this.#native.write(data));
  }
  close() {
    this.#native.close();
  }
}

/** The access and flags `PipeClient` opens the pipe with (`CreateFileW`). */
export function pipeClientOpenFlags() {
  return native.pipeClientOpenFlags();
}
