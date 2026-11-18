// Speech test clips by hash (8C Task 1; used by Tasks 12, 22 and 23). No media file is ever
// committed (media §2.8, owner decision 6): `testdata/speech-fixtures.json` lists the few clips
// the unit and e2e rows use, by corpus, archive, member path and SHA-256, and
// `testdata/speech-gate/corpora.json` pins each corpus archive by URL and SHA-256.
//
//   node scripts/speech-fixtures.mjs [--cache <dir>] [--only <id>,…]
//
// Each needed archive is downloaded into `<cache>/archives/` (default `$FIN_SPEECH_FIXTURES`,
// else the git-ignored `.cache/speech-fixtures/`) and **verified against its pinned SHA-256
// before it is read**; only the listed members are extracted, to
// `<cache>/files/<corpus>/<member>`, each checked against its own SHA-256. An archive without a
// pinned SHA-256 (an owed one, e.g. a corpus too large to hash yet) is never fetched. A file
// already present with the right hash is reused; nothing else is downloaded.
import { createReadStream, existsSync, readFileSync } from "node:fs";
import { join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { extractTarGz, fetchPinned, memberName, sha256File } from "./archive.mjs";

const HEX64 = /^[0-9a-f]{64}$/;

export function readLists(root) {
  const read = (p) => JSON.parse(readFileSync(join(root, p), "utf8"));
  return { corpora: read("testdata/speech-gate/corpora.json"), fixtures: read("testdata/speech-fixtures.json") };
}

/** Where an archive is cached: by its SHA-256, so two corpora's `test.tar.gz` never collide. */
export function archivePath(cacheDir, a) {
  if (!PLAIN.test(a.name ?? "")) throw new Error(`archive name ${JSON.stringify(a.name)} is not a plain name`);
  return join(cacheDir, "archives", `${a.sha256}-${a.name}`);
}

/** A corpus id, an archive name: one plain path segment. */
const PLAIN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

/** The destination of a member, refusing a path that leaves `<cache>/files/<corpus>/`. */
function fileFor(cacheDir, corpus, member) {
  if (!PLAIN.test(corpus ?? "")) throw new Error(`corpus id ${JSON.stringify(corpus)} is not a plain name`);
  const base = join(cacheDir, "files", corpus);
  const p = normalize(join(base, memberName(member)));
  if (!p.startsWith(base + sep)) throw new Error(`${corpus}: member ${member} leaves the cache`);
  return p;
}

/** Fetches and extracts `fixtures` (all, or the ids in `only`). Returns `[{id, path}]`. */
export async function fetchFixtures({ corpora, fixtures }, { cacheDir, fetchFn = fetch, only } = {}) {
  const wanted = fixtures.fixtures.filter((f) => !only || only.includes(f.id));
  const out = [];
  const groups = new Map();
  for (const f of wanted) {
    const corpus = corpora.corpora.find((c) => c.id === f.corpus);
    const a = corpus?.archives?.find((x) => x.name === f.archive);
    if (!a) throw new Error(`${f.id}: corpus ${f.corpus} has no archive ${f.archive} in corpora.json`);
    if (!HEX64.test(a.sha256 ?? "")) throw new Error(`${f.id}: ${f.corpus}/${f.archive} has no pinned SHA-256 (${a.sha256Owed ?? "not recorded"}); it is never fetched`);
    if (!HEX64.test(f.sha256 ?? "")) throw new Error(`${f.id}: no pinned SHA-256 for the file`);
    const path = fileFor(cacheDir, f.corpus, f.member);
    out.push({ id: f.id, path });
    if (existsSync(path) && (await sha256File(path)) === f.sha256) continue;
    const key = `${f.corpus}/${a.sha256}`;
    if (!groups.has(key)) groups.set(key, { corpus: f.corpus, archive: a, members: new Map() });
    groups.get(key).members.set(f.member, { dest: path, sha256: f.sha256 });
  }
  for (const g of groups.values()) {
    const at = archivePath(cacheDir, g.archive);
    await fetchPinned(g.archive.url, at, g.archive.sha256, { fetchFn, label: `${g.corpus}/${g.archive.name}`, bytes: g.archive.bytes });
    try {
      await extractTarGz(createReadStream(at), g.members);
    } catch (e) {
      throw new Error(`${g.corpus}/${g.archive.name}: ${e.message}`);
    }
  }
  return out;
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const root = arg(argv, "--root") ?? process.cwd();
  const cacheDir = arg(argv, "--cache") ?? env.FIN_SPEECH_FIXTURES ?? join(root, ".cache/speech-fixtures");
  const only = arg(argv, "--only")?.split(",");
  for (const f of await fetchFixtures(readLists(root), { cacheDir, only })) console.log(`${f.id} ${f.path}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`speech-fixtures: ${err.message}`);
    process.exitCode = 1;
  });
}
