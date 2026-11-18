// The eval fixture cache (plan 7H Task 2). Fixtures are pinned by hash in `evals/fixtures.json`
// (checked by `check-eval-fixtures.mjs`) and live outside the tracked tree, in the local cache
// `FIN_MEDIA_FIXTURES` (sp6 §13.3), at `<cache>/<first 16 hex of SHA-256>/<file>`:
//
//   node scripts/fixture-cache.mjs fetch|derive|path <id> [--cache <dir>] [--root <checkout>]
//
// - `fetch <id>` downloads a `url` item (streamed, read only up to its pinned size) and keeps it
//   only if its SHA-256 is the pinned one; a cached file with another hash is deleted.
// - `derive <id>` rebuilds a `derived` item from its sources (fetched or derived first) by its
//   recorded recipe, in memory and deterministically, and keeps the output only if its SHA-256
//   is the pinned one (the error names the hash and size it got, which is how an item is pinned).
// - `path <id>` prints where the item is, failing (with the command to run) when it is missing.
// The cache is `--cache`, else `FIN_MEDIA_FIXTURES`; there is no default. A cache inside the
// work tree is refused unless it is under `archive/` (git-ignored): media never sits in a
// tracked path.
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { fetchPinned, sha256File, sha256Hex } from "./archive.mjs";
import { MANIFEST, checkManifest } from "./check-eval-fixtures.mjs";

/** Hex digits of the SHA-256 that name an item's cache folder. */
export const PREFIX = 16;

/** Where `item` sits in `cacheDir`. */
export const cachePath = (cacheDir, item) => join(cacheDir, item.sha256.slice(0, PREFIX), item.file);

/** `evals/fixtures.json` under `root`, refused unless the gate would pass it. */
export function readManifest(root) {
  const m = JSON.parse(readFileSync(join(root, MANIFEST), "utf8"));
  const errs = checkManifest(m, { allowLoopback: true });
  if (errs.length) throw new Error(`${MANIFEST} is not valid:\n  ${errs.join("\n  ")}`);
  return m;
}

function itemOf(m, id) {
  const it = m.items.find((x) => x.id === id);
  if (!it) throw new Error(`no item ${id} in ${MANIFEST}`);
  return it;
}

const verb = (it) => (it.derived ? "derive" : "fetch");
const inside = (p, dir) => p === dir || p.startsWith(dir.endsWith(sep) ? dir : dir + sep);

/** `p` with its nearest existing ancestor's links resolved, so a link cannot hide where it writes. */
function realish(p) {
  let head = resolve(p);
  const rest = [];
  while (!existsSync(head)) {
    rest.unshift(basename(head));
    const up = dirname(head);
    if (up === head) break;
    head = up;
  }
  return join(realpathSync.native(head), ...rest);
}

/** The work tree `root` belongs to: its git top level, else `root` itself. */
function workTree(root) {
  const git = spawnSync("git", ["rev-parse", "--show-toplevel"], { cwd: root, encoding: "utf8" });
  return realpathSync.native(git.status === 0 && git.stdout.trim() ? git.stdout.trim() : root);
}

/** Throws when `cacheDir` is inside the work tree of `root` but not under its `archive/`. */
export function checkDestination(cacheDir, root) {
  const tree = workTree(root);
  const dest = realish(cacheDir);
  if (inside(dest, tree) && !inside(dest, join(tree, "archive"))) {
    throw new Error(`the cache ${cacheDir} is inside the work tree outside archive/: fixtures never sit in a tracked path (use a folder outside the checkout, or under archive/)`);
  }
}

/** Throws when `p` is a link (even a dangling one) or not a plain file/folder; a missing `p` is fine. */
function refuseLink(p) {
  let st;
  try {
    st = lstatSync(p);
  } catch (e) {
    if (e.code === "ENOENT") return;
    throw e;
  }
  if (st.isSymbolicLink()) throw new Error(`${p} is a symbolic link: the cache never follows one (it could lead into a tracked path)`);
}

/**
 * Makes `dest`'s folder and refuses when it, or `dest`, is a link, or when the folder really sits
 * in the work tree outside `archive/`: `checkDestination` resolves only the cache root, and a
 * link inside the cache would carry a write anywhere. Run before the folder is written to and
 * again just before the rename.
 */
function guardDest(dest, root) {
  const dir = dirname(dest);
  refuseLink(dir);
  mkdirSync(dir, { recursive: true });
  refuseLink(dir);
  checkDestination(realpathSync.native(dir), root);
  refuseLink(dest);
  refuseLink(`${dest}.part`);
}

/** The cached path of `id`, which must be there at its pinned size (the hash is checked by
 * `fetch` and `derive`). */
export function itemPath(m, id, { cacheDir }) {
  const it = itemOf(m, id);
  const p = cachePath(cacheDir, it);
  refuseLink(dirname(p));
  refuseLink(p);
  if (!existsSync(p) || statSync(p).size !== it.bytes) throw new Error(`${id} is not in the cache (${p}): run \`node scripts/fixture-cache.mjs ${verb(it)} ${id}\``);
  return p;
}

/** Downloads `id` (a `url` item) into the cache unless it is there with its pinned hash. */
export async function fetchItem(m, id, { cacheDir, root, fetchFn = fetch }) {
  checkDestination(cacheDir, root);
  const it = itemOf(m, id);
  if (it.derived) throw new Error(`${id} is derived, never fetched: run \`node scripts/fixture-cache.mjs derive ${id}\``);
  const dest = cachePath(cacheDir, it);
  guardDest(dest, root);
  const opts = { fetchFn, label: id, bytes: it.bytes };
  if (existsSync(dest)) return fetchPinned(it.url, dest, it.sha256, opts); // verified, never rewritten
  // Downloaded beside `dest`, moved in only after the folder is checked again.
  const stage = mkdtempSync(join(dirname(dest), ".stage-"));
  try {
    const staged = await fetchPinned(it.url, join(stage, it.file), it.sha256, opts);
    guardDest(dest, root);
    renameSync(staged, dest);
    return dest;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

/** Builds `id` from its sources by its recipe (a `url` item is fetched). */
export async function deriveItem(m, id, opts) {
  checkDestination(opts.cacheDir, opts.root);
  const it = itemOf(m, id);
  if (!it.derived) return fetchItem(m, id, opts);
  const dest = cachePath(opts.cacheDir, it);
  guardDest(dest, opts.root);
  if (existsSync(dest) && (await sha256File(dest)) === it.sha256) return dest;
  const from = typeof it.derived.from === "string" ? [it.derived.from] : it.derived.from;
  const inputs = [];
  for (const f of from) inputs.push({ id: f, bytes: readFileSync(await deriveItem(m, f, opts)) });
  const out = RUN[it.derived.recipe.kind](it, inputs);
  const got = sha256Hex(out);
  if (got !== it.sha256 || out.length !== it.bytes) {
    throw new Error(`${id}: SHA-256 mismatch (expected ${it.sha256}, ${it.bytes} bytes; got ${got}, ${out.length} bytes); nothing was written`);
  }
  guardDest(dest, opts.root);
  const part = `${dest}.part`;
  rmSync(part, { force: true });
  writeFileSync(part, out, { flag: "wx" });
  guardDest(dest, opts.root);
  renameSync(part, dest);
  return dest;
}

/** RIFF WAVE, PCM or float, as the recipes read and write it. `encode` writes the canonical
 * 44-byte header (only `fmt ` and `data`), so an output depends on the samples alone. */
export const wav = {
  decode(buf) {
    if (buf.length < 12 || buf.toString("latin1", 0, 4) !== "RIFF" || buf.toString("latin1", 8, 12) !== "WAVE") throw new Error("not a WAV file");
    let fmt;
    let data;
    for (let at = 12; at + 8 <= buf.length; ) {
      const id = buf.toString("latin1", at, at + 4);
      const size = buf.readUInt32LE(at + 4);
      const body = buf.subarray(at + 8, Math.min(buf.length, at + 8 + size));
      if (id === "fmt ") {
        const tag = body.readUInt16LE(0);
        fmt = { format: tag === 0xfffe ? body.readUInt16LE(24) : tag, channels: body.readUInt16LE(2), rate: body.readUInt32LE(4), bits: body.readUInt16LE(14) };
      } else if (id === "data") data = body;
      at += 8 + size + (size & 1);
    }
    if (!fmt || !data) throw new Error("a WAV file without fmt or data");
    if (fmt.format !== 1 && fmt.format !== 3) throw new Error(`WAV format ${fmt.format} is neither PCM nor float`);
    if (!fmt.channels || !fmt.bits || fmt.bits % 8) throw new Error("a WAV file with no whole-byte frames");
    return { fmt, data };
  },
  encode({ format, channels, rate, bits }, data) {
    const h = Buffer.alloc(44);
    const block = (channels * bits) / 8;
    h.write("RIFF", 0, "latin1");
    h.writeUInt32LE(36 + data.length, 4);
    h.write("WAVEfmt ", 8, "latin1");
    h.writeUInt32LE(16, 16);
    h.writeUInt16LE(format, 20);
    h.writeUInt16LE(channels, 22);
    h.writeUInt32LE(rate, 24);
    h.writeUInt32LE(rate * block, 28);
    h.writeUInt16LE(block, 32);
    h.writeUInt16LE(bits, 34);
    h.write("data", 36, "latin1");
    h.writeUInt32LE(data.length, 40);
    return Buffer.concat([h, data, data.length & 1 ? Buffer.alloc(1) : Buffer.alloc(0)]);
  },
};

const sameFmt = (a, b) => a.format === b.format && a.channels === b.channels && a.rate === b.rate && a.bits === b.bits;
/** The first frame at or after `us` (exact: integer microseconds times an integer rate). */
const frameAt = (us, rate) => Number((BigInt(us) * BigInt(rate) + 999_999n) / 1_000_000n);

const XML_ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
const unescapeXml = (s) =>
  s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (all, e) => {
    if (e[0] !== "#") return XML_ENTITIES[e] ?? all;
    return String.fromCodePoint(e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10));
  });
const attrs = (s) => Object.fromEntries([...s.matchAll(/([\w:.-]+)\s*=\s*"([^"]*)"/g)].map((a) => [a[1], unescapeXml(a[2])]));
const secondsToUs = (s, at) => {
  if (!/^\d+(\.\d+)?$/.test(s ?? "")) throw new Error(`${at}: a word without a start or end time`);
  return Math.round(Number(s) * 1e6);
};

/** Each recipe kind: `(item, [{id, bytes}]) → Buffer`. Pure functions of the sources' bytes. */
export const RUN = {
  segment(it, [src]) {
    const { fmt, data } = wav.decode(src.bytes);
    const block = (fmt.channels * fmt.bits) / 8;
    const frames = Math.floor(data.length / block);
    const [a, b] = [frameAt(it.segment.startUs, fmt.rate), frameAt(it.segment.endUs, fmt.rate)];
    if (b > frames) throw new Error(`${it.id}: the segment ends after ${src.id} (${frames} frames)`);
    return wav.encode(fmt, data.subarray(a * block, b * block));
  },
  concat(it, inputs) {
    const parts = inputs.map((x) => ({ id: x.id, ...wav.decode(x.bytes) }));
    const fmt = parts[0].fmt;
    for (const p of parts) if (!sameFmt(p.fmt, fmt)) throw new Error(`${it.id}: the format differs between ${parts[0].id} and ${p.id}`);
    return wav.encode(fmt, Buffer.concat(parts.map((p) => p.data)));
  },
  amiWords(it, inputs) {
    const { asset, speakers, fillers = [] } = it.derived.recipe;
    const filler = new Set(fillers.map((f) => f.toLowerCase()));
    const rows = [];
    for (const x of inputs) {
      const head = x.bytes.toString("latin1", 0, 200);
      const text = x.bytes.toString(/encoding="(ISO-8859-1|latin-?1)"/i.test(head) ? "latin1" : "utf8");
      for (const w of text.matchAll(/<w\b([^>]*?)>([^<]*)<\/w>/g)) {
        const a = attrs(w[1]);
        if (a.punc === "true") continue;
        const id = a["nite:id"];
        if (!id) throw new Error(`${x.id}: a word without nite:id`);
        const word = unescapeXml(w[2]).trim();
        const row = { asset, id, startUs: secondsToUs(a.starttime, id), endUs: secondsToUs(a.endtime, id), text: word };
        if (filler.has(word.toLowerCase())) row.filler = true;
        row.speaker = speakers[x.id];
        rows.push(row);
      }
    }
    rows.sort((p, q) => p.startUs - q.startUs || p.endUs - q.endUs || (p.id < q.id ? -1 : p.id > q.id ? 1 : 0));
    return Buffer.from(`${JSON.stringify(rows)}\n`);
  },
};

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

const USAGE = "usage: node scripts/fixture-cache.mjs fetch|derive|path <id> [--cache <dir>] [--root <checkout>]";

/** The CLI; returns the exit code. */
export async function main(argv = process.argv.slice(2), env = process.env, io = console) {
  const [cmd, id] = argv;
  if (!["fetch", "derive", "path"].includes(cmd) || !id || id.startsWith("--")) {
    io.error(USAGE);
    return 2;
  }
  try {
    const root = resolve(arg(argv, "--root") ?? process.cwd());
    const cache = arg(argv, "--cache") ?? env.FIN_MEDIA_FIXTURES;
    if (!cache) throw new Error("FIN_MEDIA_FIXTURES is not set (or pass --cache <dir>): the fixture cache has no default");
    const cacheDir = resolve(cache);
    const m = readManifest(root);
    const opts = { cacheDir, root };
    const path = cmd === "path" ? itemPath(m, id, opts) : cmd === "fetch" ? await fetchItem(m, id, opts) : await deriveItem(m, id, opts);
    io.log(path);
    return 0;
  } catch (e) {
    io.error(`fixture-cache: ${e.message}`);
    return 1;
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) process.exitCode = await main();
