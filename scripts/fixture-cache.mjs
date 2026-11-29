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
// - `font <entry>` downloads the files of a font catalog entry (`fixture-fonts.mjs`) to
//   `<cache>/fonts/<sha256>`, trying the catalog's sources in order, each SHA-256-checked.
// The cache is `--cache`, else `FIN_MEDIA_FIXTURES`; there is no default. A cache inside the
// work tree is refused unless it is under `archive/` (git-ignored): media never sits in a
// tracked path.
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { Readable } from "node:stream";
import { extractTarGz, extractZip, fetchPinned, sha256File, sha256Hex } from "./archive.mjs";
import { MANIFEST, checkManifest } from "./check-eval-fixtures.mjs";
import { catalogFiles, fontPath, readCatalog } from "./fixture-fonts.mjs";
import { RUN, wav } from "./fixture-recipes.mjs";

export { RUN, fontPath, wav };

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
  if (it.member) return (await fetchMembers(m, [id], { cacheDir, root, fetchFn }))[0];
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

/** How the body is cut up on its way to the unpacker, and how far a read may run ahead of a
 * member's end before that member's own `within` counts as passed. */
const PIECE = 16 * 1024;
const SLACK = 256 * 1024;

/** The body of `res`, ended once more than `within` bytes would pass (`state.cut` says so); `state.read` counts what passed. */
async function* boundedBody(res, within, state) {
  let n = 0;
  const reader = res.body.getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return;
      // In pieces of at most PIECE bytes, so the unpacking never runs far behind `state.read`.
      for (let at = 0; at < value.length; at += PIECE) {
        const piece = value.subarray(at, at + PIECE);
        if (n + piece.length > within) {
          state.cut = true;
          state.read = within;
          yield Buffer.from(piece.subarray(0, within - n));
          return;
        }
        n += piece.length;
        state.read = n;
        yield Buffer.from(piece);
      }
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

/**
 * Fetches the `member` items `ids` (each one file inside the archive at its `url`) that are not
 * in the cache, reading each archive once for all of them: a `.tar.gz` is streamed and the read
 * stops after the last listed member, a `.zip` is downloaded whole into a stage first. Either
 * read stops at the largest `within` of the group, and each member is held to its own (see
 * `own` below), so a member that is not where its pin says never pulls a whole corpus. Each member must have its pinned SHA-256 and size; a cached file with
 * another hash is deleted. Returns the cached paths, in the order of `ids`.
 */
export async function fetchMembers(m, ids, { cacheDir, root, fetchFn = fetch }) {
  checkDestination(cacheDir, root);
  const out = new Map();
  const groups = new Map();
  for (const id of ids) {
    const it = itemOf(m, id);
    if (!it.member) throw new Error(`${id} is not an archive member`);
    const dest = cachePath(cacheDir, it);
    guardDest(dest, root);
    if (existsSync(dest)) {
      if ((await sha256File(dest)) === it.sha256) {
        out.set(id, dest);
        continue;
      }
      rmSync(dest, { force: true });
    }
    if (!groups.has(it.url)) groups.set(it.url, []);
    groups.get(it.url).push(it);
  }
  for (const [url, group] of groups) {
    const within = Math.max(...group.map((it) => it.member.within));
    const label = group.map((it) => it.id).join(", ");
    mkdirSync(cacheDir, { recursive: true });
    const stage = mkdtempSync(join(cacheDir, ".stage-"));
    try {
      const state = { cut: false, read: 0 };
      // Each member is held to its own `within`: in a `.tar.gz`, by the bytes read when it is
      // written (the read runs up to SLACK ahead of the unpacking, which is allowed); a `.zip`
      // is read whole, so its size must be within every member's.
      const own = (it, read, slack = SLACK) => {
        if (read > it.member.within + slack) throw new Error(`${it.id}: read ${read} bytes of ${url} before it was complete, more than its within (${it.member.within} bytes)`);
      };
      const want = new Map(group.map((it, i) => [it.member.path, { dest: join(stage, `${i}-${it.file}`), sha256: it.sha256, bytes: it.bytes, onEnd: () => own(it, state.read) }]));
      const res = await fetchFn(url, { redirect: "follow" });
      if (!res.ok || !res.body) throw new Error(`${label}: HTTP ${res.status}`);
      try {
        if (/\.zip$/i.test(new URL(url).pathname)) {
          const chunks = [];
          for await (const c of boundedBody(res, within, state)) chunks.push(c);
          if (state.cut) throw new Error("cut");
          for (const it of group) own(it, state.read, 0);
          writeFileSync(join(stage, "archive.zip"), Buffer.concat(chunks), { flag: "wx" });
          extractZip(join(stage, "archive.zip"), want);
        } else await extractTarGz(Readable.from(boundedBody(res, within, state), { highWaterMark: 1 }), want);
      } catch (e) {
        if (state.cut) throw new Error(`${label}: read more than the pinned within (${within} bytes) of ${url} without the listed members`);
        throw new Error(e.message.includes(url) ? e.message : `${label}: ${e.message}`);
      }
      group.forEach((it, i) => {
        const staged = join(stage, `${i}-${it.file}`);
        if (statSync(staged).size !== it.bytes) throw new Error(`${it.id}: ${statSync(staged).size} bytes, the pin says ${it.bytes}`);
        const dest = cachePath(cacheDir, it);
        guardDest(dest, root);
        renameSync(staged, dest);
        out.set(it.id, dest);
      });
    } finally {
      rmSync(stage, { recursive: true, force: true });
    }
  }
  return ids.map((id) => out.get(id));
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
  // Members of one archive are read together, in one pass, before the sources are resolved.
  const members = from.filter((f) => itemOf(m, f).member);
  if (members.length) await fetchMembers(m, members, opts);
  const inputs = [];
  for (const f of from) inputs.push({ id: f, file: itemOf(m, f).file, bytes: readFileSync(await deriveItem(m, f, opts)) });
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

/** Downloads the files of font catalog entry `entry` into the cache unless they are there with their pinned hash; their paths. */
export async function fetchFont(entry, { cacheDir, root, catalog = readCatalog(), fetchFn = fetch }) {
  checkDestination(cacheDir, root);
  const out = [];
  for (const f of catalogFiles(catalog, entry)) {
    const dest = fontPath(cacheDir, f.sha256);
    guardDest(dest, root);
    const opts = { fetchFn, label: `font ${entry} (${f.sha256.slice(0, 12)})`, bytes: f.size };
    // A cached file is kept when it hashes right; one with other bytes is deleted and fetched again.
    if (existsSync(dest) && (await sha256File(dest)) === f.sha256) {
      out.push(dest);
      continue;
    }
    rmSync(dest, { force: true });
    const errors = [];
    for (const url of f.urls) {
      const stage = mkdtempSync(join(dirname(dest), ".stage-"));
      try {
        const staged = await fetchPinned(url, join(stage, f.sha256), f.sha256, opts);
        guardDest(dest, root);
        renameSync(staged, dest);
        break;
      } catch (e) {
        errors.push(e.message);
      } finally {
        rmSync(stage, { recursive: true, force: true });
      }
    }
    if (!existsSync(dest)) throw new Error(`font ${entry}: no source served its pinned file: ${errors.join("; ")}`);
    out.push(dest);
  }
  return out;
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

const USAGE = "usage: node scripts/fixture-cache.mjs fetch|derive|path <id> | font <entry> [--cache <dir>] [--root <checkout>]";

/** The CLI; returns the exit code. */
export async function main(argv = process.argv.slice(2), env = process.env, io = console) {
  const [cmd, id] = argv;
  if (!["fetch", "derive", "path", "font"].includes(cmd) || !id || id.startsWith("--")) {
    io.error(USAGE);
    return 2;
  }
  try {
    const root = resolve(arg(argv, "--root") ?? process.cwd());
    const cache = arg(argv, "--cache") ?? env.FIN_MEDIA_FIXTURES;
    if (!cache) throw new Error("FIN_MEDIA_FIXTURES is not set (or pass --cache <dir>): the fixture cache has no default");
    const cacheDir = resolve(cache);
    if (cmd === "font") {
      for (const p of await fetchFont(id, { cacheDir, root })) io.log(p);
      return 0;
    }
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
