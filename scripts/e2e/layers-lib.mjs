// Helpers of the "layers" e2e scenario (6D Task 25): the generated fixtures (a PNG with alpha,
// an SVG, a `.cube` LUT and a dotLottie template, all made here in code: no media is committed or
// downloaded), the goldens' directory and blessing, and the T0 entry of a fixture set.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32 } from "node:zlib";
import { assertEqual, log } from "./lib.mjs";
import { machineClass } from "./look-lib.mjs";

export const GOLDEN_DIR = fileURLToPath(new URL("./layers-golden", import.meta.url));

/** Whether goldens are rewritten: `E2E_LAYERS_BLESS=1`, refused under `CI` like the look's. */
export function blessing(env = process.env) {
  if (env.E2E_LAYERS_BLESS !== "1") return false;
  if (env.CI) throw new Error("E2E_LAYERS_BLESS is refused under CI: bless locally and commit the goldens");
  return true;
}

const chunk = (type, data) => {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "latin1");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])) >>> 0, 0);
  return Buffer.concat([head, data, crc]);
};

/**
 * `data` as a zlib stream of stored (uncompressed) deflate blocks, with its Adler-32: the same
 * bytes from every Node and zlib version (a compressor's output may change between them, and
 * the fixtures' digest keys the T0 goldens).
 */
export function zlibStored(data) {
  const parts = [Buffer.from([0x78, 0x01])];
  for (let at = 0; at < data.length || at === 0; at += 65535) {
    const block = data.subarray(at, Math.min(data.length, at + 65535));
    const head = Buffer.alloc(5);
    head[0] = at + 65535 >= data.length ? 1 : 0;
    head.writeUInt16LE(block.length, 1);
    head.writeUInt16LE(~block.length & 0xffff, 3);
    parts.push(head, block);
    if (data.length === 0) break;
  }
  let a = 1;
  let b = 0;
  for (const byte of data) {
    a = (a + byte) % 65521;
    b = (b + a) % 65521;
  }
  const adler = Buffer.alloc(4);
  adler.writeUInt32BE(((b << 16) | a) >>> 0, 0);
  parts.push(adler);
  return Buffer.concat(parts);
}

/** An 8-bit RGBA PNG of `width × height` whose pixel `(x, y)` is `pixel(x, y)` (`[r, g, b, a]`). */
export function pngBytes(width, height, pixel) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    const row = y * (width * 4 + 1);
    for (let x = 0; x < width; x++) raw.set(pixel(x, y), row + 1 + x * 4);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([sig, chunk("IHDR", ihdr), chunk("IDAT", zlibStored(raw)), chunk("IEND", Buffer.alloc(0))]);
}

/** The image layer's picture: 400 × 300, a warm diagonal ramp, a transparent hole in its middle. */
export const picturePng = () =>
  pngBytes(400, 300, (x, y) => {
    const hole = (x - 200) ** 2 + (y - 150) ** 2 < 60 ** 2;
    return [Math.round((255 * x) / 399), Math.round((160 * y) / 299), 60, hole ? 0 : 255];
  });

/** The SVG: a 320 × 160 badge (a gradient, a ring and a bar), no text and nothing external. */
export const BADGE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="160" viewBox="0 0 320 160">
  <defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#ff8000"/><stop offset="1" stop-color="#0040ff"/></linearGradient></defs>
  <rect x="8" y="8" width="304" height="144" rx="24" fill="url(#g)"/>
  <circle cx="80" cy="80" r="44" fill="none" stroke="#ffffff" stroke-width="12"/>
  <rect x="150" y="64" width="140" height="32" rx="8" fill="#ffffff" fill-opacity="0.8"/>
</svg>
`;

/** A 9³ `.cube` LUT: a teal-and-orange grade (shadows cooler, highlights warmer), exact decimals. */
export function gradeCube() {
  const n = 9;
  const lines = ["# e2e layers fixture", 'TITLE "teal-orange"', `LUT_3D_SIZE ${n}`, "DOMAIN_MIN 0.0 0.0 0.0", "DOMAIN_MAX 1.0 1.0 1.0"];
  const clamp = (v) => Math.min(1, Math.max(0, v));
  for (let b = 0; b < n; b++) {
    for (let g = 0; g < n; g++) {
      for (let r = 0; r < n; r++) {
        const [R, G, B] = [r, g, b].map((i) => i / (n - 1));
        const l = (R + G + B) / 3;
        const out = [clamp(R + 0.12 * (l - 0.4)), clamp(G + 0.02 * (l - 0.5)), clamp(B - 0.12 * (l - 0.6))];
        lines.push(out.map((v) => v.toFixed(6)).join(" "));
      }
    }
  }
  return `${lines.join("\n")}\n`;
}

/** A 120 × 120 rounded square centred on `(cx, cy)`, sliding `dx` px right over the template; `sid` makes its colour a slot. */
function square(cx, cy, dx, colour, sid) {
  const fill = { ty: "fl", c: { a: 0, k: colour, ...(sid ? { sid } : {}) }, o: { a: 0, k: 100 }, r: 1 };
  return {
    ty: 4, ip: 0, op: 120, st: 0, sr: 1,
    ks: {
      o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, a: { a: 0, k: [0, 0, 0] }, s: { a: 0, k: [100, 100, 100] },
      p: { a: 1, k: [{ t: 0, s: [cx, cy, 0], o: { x: [0.4], y: [0] }, i: { x: [0.6], y: [1] } }, { t: 120, s: [cx + dx, cy, 0] }] },
    },
    shapes: [{ ty: "gr", it: [
      { ty: "rc", d: 1, p: { a: 0, k: [0, 0] }, s: { a: 0, k: [120, 120] }, r: { a: 0, k: 24 } },
      fill,
      { ty: "tr", p: { a: 0, k: [0, 0] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] }, r: { a: 0, k: 0 }, o: { a: 0, k: 100 } },
    ] }],
  };
}

/** The Lottie template: 600 × 200 at 30 fps, 4 s; two sliding squares, the left one's colour the colour slot `fill`. No fonts, no images. */
export const TEMPLATE = {
  v: "5.7.0", fr: 30, ip: 0, op: 120, w: 600, h: 200, assets: [],
  slots: { fill: { p: { a: 0, k: [1, 0, 0] } } },
  layers: [square(90, 100, 120, [1, 0, 0, 1], "fill"), square(420, 100, 90, [0, 0.4, 1, 1])],
};

/** A stored (uncompressed) zip of `members` (`[name, text]`), with fixed timestamps. */
export function zipBytes(members) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, text] of members) {
    const data = Buffer.from(text, "utf8");
    const fileName = Buffer.from(name, "utf8");
    const crc = crc32(data) >>> 0;
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4); // version needed
    local.writeUInt16LE(0, 6); // flags
    local.writeUInt16LE(0, 8); // stored
    local.writeUInt16LE(0, 10); // time
    local.writeUInt16LE(0x21, 12); // 1980-01-01
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(fileName.length, 26);
    local.writeUInt16LE(0, 28);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0, 8);
    central.writeUInt16LE(0, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0x21, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(data.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(fileName.length, 28);
    central.writeUInt32LE(offset, 42);
    locals.push(local, fileName, data);
    centrals.push(central, fileName);
    offset += local.length + fileName.length + data.length;
  }
  const dir = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(members.length, 8);
  end.writeUInt16LE(members.length, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, dir, end]);
}

/** The dotLottie of [`TEMPLATE`]: `manifest.json` and `animations/main.json`. */
export const templateLottie = () =>
  zipBytes([
    ["manifest.json", JSON.stringify({ version: "1.0", generator: "finisher e2e layers", animations: [{ id: "main" }] })],
    ["animations/main.json", JSON.stringify(TEMPLATE)],
  ]);

/** Writes the four generated still fixtures into `dir`: `{png, svg, cube, lottie}` paths. */
export function writeStills(dir) {
  const files = { png: join(dir, "picture.png"), svg: join(dir, "badge.svg"), cube: join(dir, "grade.cube"), lottie: join(dir, "slide.lottie") };
  writeFileSync(files.png, picturePng());
  writeFileSync(files.svg, BADGE_SVG);
  writeFileSync(files.cube, gradeCube());
  writeFileSync(files.lottie, templateLottie());
  return files;
}

const T0_NOTE =
  "T0 hashes (BLAKE3 of the CPU reference's RGBA8, drawn by `fin-workers media --replay --reference` over the worker's own pictures) of the e2e layers scenario, per fixture set. An entry is keyed by the SHA-256 of every generated asset (the AV1 clips and matte from make_fixture, whose SVT-AV1 bytes may differ between machine classes, and the PNG, SVG, LUT and template written in code) and names the machine class it was recorded on: SVG rasters (resvg's tiny-skia SIMD) are not cross-architecture T0 (6D Decision 25), so an entry is compared only on its own class. A machine with no entry compares nothing (E2E_LAYERS_REQUIRE_T0=1 fails instead); E2E_LAYERS_BLESS=1 records one.";

/** Checks `frames` (`[{at, blake3}]`) against the T0 entry for `fixtures` on this machine class, or records one when blessing. */
export function checkT0(frames, fixtures, { bless = blessing() } = {}) {
  const path = join(GOLDEN_DIR, "t0.json");
  const doc = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : { note: T0_NOTE, entries: [] };
  const cls = machineClass();
  const entry = doc.entries.find((e) => e.fixtures === fixtures && e.class === cls);
  if (bless) {
    doc.note = T0_NOTE;
    doc.entries = [...doc.entries.filter((e) => !(e.fixtures === fixtures && e.class === cls)), { class: cls, fixtures, frames }];
    mkdirSync(GOLDEN_DIR, { recursive: true });
    writeFileSync(path, `${JSON.stringify(doc, null, 2)}\n`);
    log(`blessed t0.json (${cls})`);
  } else if (!entry) {
    if (process.env.E2E_LAYERS_REQUIRE_T0 === "1") throw new Error(`no T0 entry for these fixtures (${cls}, sha256 ${fixtures}); bless one with E2E_LAYERS_BLESS=1`);
    log(`T0: no entry for these fixtures (${cls}, sha256 ${fixtures.slice(0, 16)}…): not compared`);
  } else {
    assertEqual(frames, entry.frames, `T0 hashes (entry recorded on ${entry.class})`);
    log(`T0: ${frames.length} hashes equal the entry recorded on ${entry.class}`);
  }
}
