// One side of `ring_seqlock_writer_reader` (6F Task 14) in a `worker_threads` worker: the writer
// appends frames whose samples are their own frame number (`L = f`, `R = −f`, exact in `f32`
// below 2²⁴) in blocks of varying size; the reader copies windows near the head with
// `fillWindow` and checks every frame it was served. `done` (shared) ends the reader.
import { parentPort, workerData } from "node:worker_threads";
import { fillWindow, PcmSpan } from "../../src/audio/pcm-ring.ts";

const { role, span: buffer, done: doneBuffer, frames } = workerData as { role: "writer" | "reader"; span: SharedArrayBuffer; done: SharedArrayBuffer; frames: number };
const span = new PcmSpan(buffer);
const done = new Int32Array(doneBuffer);

if (role === "writer") {
  const l = new Float32Array(5000);
  const r = new Float32Array(5000);
  let f = 0;
  let blocks = 0;
  while (f < frames) {
    const n = Math.min(frames - f, 500 + ((blocks * 7919) % 4500));
    for (let i = 0; i < n; i++) {
      l[i] = f + i;
      r[i] = -(f + i);
    }
    span.append([l, r], n);
    f += n;
    blocks++;
  }
  Atomics.store(done, 0, 1);
  parentPort?.postMessage({ blocks, frames: f });
} else {
  const n = 256;
  const dst = new Float32Array(2 * n);
  let reads = 0;
  let served = 0;
  let short = 0;
  let wrong = 0;
  let seed = 1;
  while (Atomics.load(done, 0) === 0) {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    const hi = span.hi;
    // Anywhere in the span, often right at its oldest frames, which the writer overwrites next.
    const at = Math.max(0, hi - span.capacity + (seed % span.capacity) - n);
    const got = fillWindow({ channels: 2, spans: [span] }, at, n, dst);
    reads++;
    served += got;
    if (got < n) short++;
    for (let i = 0; i < got; i++) {
      if (dst[i] !== at + i || dst[n + i] !== -(at + i)) wrong++;
    }
  }
  parentPort?.postMessage({ reads, served, short, wrong });
}
