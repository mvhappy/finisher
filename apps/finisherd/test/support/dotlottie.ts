// dotLottie fixtures for finisherd's tests (6D Task 24), generated in code: a stored (uncompressed)
// zip of `manifest.json` and `animations/main.json`, as fin-probe's `write_dotlottie` makes them.
import { writeFileSync } from "node:fs";
import { crc32 } from "node:zlib";

/** A 100 × 100 rounded square at `(cx, cy)`; `sid` makes its fill colour that slot. */
function square(cx: number, cy: number, sid?: string): unknown {
  const v = (k: unknown) => ({ a: 0, k });
  return {
    ty: 4, ip: 0, op: 30, st: 0, sr: 1,
    ks: { o: v(100), r: v(0), p: v([cx, cy, 0]), a: v([0, 0, 0]), s: v([100, 100, 100]) },
    shapes: [{ ty: "gr", it: [
      { ty: "rc", d: 1, p: v([0, 0]), s: v([100, 100]), r: v(20) },
      { ty: "fl", c: { a: 0, k: [1, 0, 0, 1], ...(sid === undefined ? {} : { sid }) }, o: v(100), r: 1 },
      { ty: "tr", p: v([0, 0]), a: v([0, 0]), s: v([100, 100]), r: v(0), o: v(100) },
    ] }],
  };
}

/**
 * A 300 × 100, 30 fps, 30-frame template with a colour slot `fill` and a number slot `fade`;
 * `name` is its `nm` (test-hooks builds read `fin-test:templateCheck:<action>` there).
 */
export function lottieTemplate(name = "ok", overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    v: "5.7.0", nm: name, fr: 30, ip: 0, op: 30, w: 300, h: 100, assets: [],
    slots: { fill: { p: { a: 0, k: [1, 0, 0] } }, fade: { p: { a: 0, k: 100 } } },
    layers: [square(60, 50, "fill"), square(230, 50)],
    ...overrides,
  };
}

function u16(n: number): Buffer {
  const b = Buffer.alloc(2);
  b.writeUInt16LE(n);
  return b;
}
function u32(n: number): Buffer {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n >>> 0);
  return b;
}

/** A stored zip of `members` (name → text), with fixed timestamps. */
export function zipStored(members: ReadonlyArray<readonly [string, string]>): Buffer {
  const local: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of members) {
    const data = Buffer.from(text);
    const nameBytes = Buffer.from(name);
    const crc = crc32(data);
    const common = [u16(20), u16(0), u16(0), u16(0), u16(0x21), u32(crc), u32(data.length), u32(data.length), u16(nameBytes.length), u16(0)];
    const header = Buffer.concat([u32(0x04034b50), ...common, nameBytes]);
    central.push(Buffer.concat([u32(0x02014b50), u16(20), ...common, u16(0), u16(0), u16(0), u32(0), u32(offset), nameBytes]));
    local.push(header, data);
    offset += header.length + data.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.concat([u32(0x06054b50), u16(0), u16(0), u16(members.length), u16(members.length), u32(dir.length), u32(offset), u16(0)]);
  return Buffer.concat([...local, dir, end]);
}

/** Writes a dotLottie holding `animation` at `path`. */
export function writeDotLottie(path: string, animation: unknown): void {
  const manifest = { version: "1.0", generator: "finisherd tests", animations: [{ id: "main" }] };
  writeFileSync(path, zipStored([["manifest.json", JSON.stringify(manifest)], ["animations/main.json", JSON.stringify(animation)]]));
}
