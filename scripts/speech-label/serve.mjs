// The labelling tool of 8C Task 23a (our own code, no dependency, never shipped):
//
//   node scripts/speech-label/serve.mjs --langs <lang,...> | --lang <lang> [--cache <dir>] [--port <n>]
//       [--token-file <path>] [--public-origin https://<host>[:<port>]]
//
// Fetches the languages' clips (drawn and reserve) by hash through speech-fixtures.mjs into the
// local cache, then serves one page on 127.0.0.1 only, behind a random token (per run, or created
// once in `--token-file` and reused on every restart), that shows the reference words in order
// (never a time: no model output and no alignment exist here) and saves
// `testdata/speech-gate/labels/<lang>/<clip>.json` through the label schema of speech-labels.mjs.
// The half (`select`/`gate`) is not shown, and clips come in key order. Every request names its
// language (`?lang=`, the first one by default); a clip of another language is not found.
// `--public-origin` is the origin a TLS proxy on the same machine answers on (a tailnet-only
// proxy, say): its Host and Origin are accepted besides the loopback ones, nothing else is.
import { execFileSync } from "node:child_process";
import { randomBytes, timingSafeEqual } from "node:crypto";
import { chmodSync, existsSync, lstatSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { clipFixtures, fetchFixtures, readLists } from "../speech-fixtures.mjs";
import { seedsDir, validateSeed } from "../speech-seeds.mjs";
import { LABELLER, SEED, TOOL, keyOf, outcome, readClips, readLabels, validateLabel, wordsOf } from "../speech-labels.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ID = /^[A-Za-z0-9._-]+$/;
const LANG = /^[a-z]{2,8}(-[A-Za-z0-9]{1,8})*$/;
const TOKEN = /^[0-9a-f]{64}$/;
const MAX_BODY = 256 * 1024;
const TYPES = { ".flac": "audio/flac", ".opus": "audio/ogg", ".mp3": "audio/mpeg" };
const HEADERS = {
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "content-security-policy": "default-src 'self'; media-src 'self' blob:; img-src 'self' data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'",
  "x-frame-options": "DENY",
};

/** The token kept in `file`: created once (random, mode 0600, in a 0700 directory when this makes
 * the directory) and read back on every later start, so a link stays valid across restarts. A
 * file that is not the owner's alone, or not a token, is refused rather than repaired. */
export function loadToken(file) {
  const dir = dirname(file);
  if (!existsSync(dir)) {
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    chmodSync(dir, 0o700);
  }
  try {
    writeFileSync(file, `${randomBytes(32).toString("hex")}\n`, { mode: 0o600, flag: "wx" });
  } catch (e) {
    if (e?.code !== "EEXIST") throw e;
  }
  const st = lstatSync(file);
  if (!st.isFile()) throw new Error(`token file ${file} is not a regular file`);
  if (typeof process.getuid === "function" && st.uid !== process.getuid()) throw new Error(`token file ${file} is not owned by this user`);
  // Windows has no mode bits (a file reads 0666): its profile's DACL keeps the token the user's.
  if (process.platform !== "win32" && st.mode & 0o077) throw new Error(`token file ${file} is readable by others (mode ${(st.mode & 0o777).toString(8)}); make it 0600`);
  const token = readFileSync(file, "utf8").trim();
  if (!TOKEN.test(token)) throw new Error(`token file ${file} does not hold a token (64 hex digits); it is not a token file`);
  return token;
}

/** `https://<host>[:<port>]` and nothing more, as a URL. */
function parseOrigin(text) {
  let u;
  try {
    u = new URL(text);
  } catch {
    throw new Error(`public origin ${JSON.stringify(text)} is not a URL`);
  }
  if (u.protocol !== "https:" || u.username || u.password || u.pathname !== "/" || u.search || u.hash || !u.hostname) {
    throw new Error(`public origin ${JSON.stringify(text)} must be https://<host>[:<port>] alone`);
  }
  return u;
}

/** Starts the server on 127.0.0.1 (port 0 = any free one). `doc`: clips.json; `langs` (or one
 * `lang`): the languages served, the first the default; `files`: Map clip id → its audio in the
 * cache (checked by hash before this is called); `token`: a fixed token (else a random one);
 * `publicOrigin`: the origin a proxy in front answers on, accepted besides the loopback one. */
/** The valid seed for `clip` of `lang` under `root`, or undefined (none, unreadable or invalid). */
function readSeed(root, lang, clip) {
  try {
    const seed = JSON.parse(readFileSync(join(seedsDir(root), lang, `${clip.id}.json`), "utf8"));
    return validateSeed(seed, clip).length ? undefined : seed;
  } catch {
    return undefined;
  }
}

export async function startServer({ root, lang, langs = lang ? [lang] : [], doc, files, token = randomBytes(32).toString("hex"), publicOrigin, toolVersion = "unknown", port = 0, today = () => new Date().toISOString().slice(0, 10) }) {
  if (!langs.length) throw new Error("no language to serve");
  const byLang = new Map();
  for (const l of langs) {
    if (!LANG.test(l)) throw new Error(`${JSON.stringify(l)} is not a language tag`);
    const entry = doc.languages?.[l];
    if (!entry?.clips?.length) throw new Error(`clips.json has no clips for ${l}`);
    byLang.set(l, { lang: l, entry, byId: new Map(entry.clips.map((c) => [c.id, c])), labelDir: join(root, "testdata/speech-gate/labels", l) });
  }
  if (!TOKEN.test(token)) throw new Error("the token is not 64 hex digits");
  const pub = publicOrigin === undefined ? undefined : parseOrigin(publicOrigin);
  const tokenBuf = Buffer.from(token);
  const page = readFileSync(join(HERE, "index.html"), "utf8").replaceAll("__TOKEN__", token);
  const script = readFileSync(join(HERE, "label.js"));
  const playScript = readFileSync(join(HERE, "play.js"));
  const soundScript = readFileSync(join(HERE, "sound.js"));

  const saved = (L) => {
    const valid = new Map();
    for (const [id, l] of readLabels(root).get(L.lang) ?? []) if (L.byId.has(id) && l && !validateLabel(l, L.byId.get(id)).length) valid.set(id, l);
    return valid;
  };
  const state = (L) => {
    const labels = saved(L);
    return { labels, o: outcome(L.entry, labels) };
  };

  let bound = port;
  // Host → the Origin a save from it must carry: the loopback one, and the public one if any.
  const hosts = new Map();
  const server = createServer((req, res) => {
    const send = (status, body, type = "application/json") => {
      if (res.headersSent) return;
      res.writeHead(status, { ...HEADERS, "content-type": type });
      res.end(typeof body === "string" || Buffer.isBuffer(body) ? body : JSON.stringify(body));
    };
    try {
      handle(req, res, send);
    } catch (e) {
      send(500, { error: String(e?.message ?? e) });
    }
  });
  function handle(req, res, send) {
    let url;
    try {
      url = new URL(req.url, "http://127.0.0.1");
    } catch {
      return send(400, { error: "bad request line" });
    }
    const given = Buffer.from(String(req.headers["x-label-token"] ?? url.searchParams.get("token") ?? ""));
    if (given.length !== tokenBuf.length || !timingSafeEqual(given, tokenBuf)) return send(403, { error: "token" });
    const host = String(req.headers.host ?? "").toLowerCase();
    if (!hosts.has(host)) return send(403, { error: "host" });
    const [, a, b, id] = url.pathname.split("/");
    if (req.method === "GET") {
      if (url.pathname === "/") return send(200, page, "text/html; charset=utf-8");
      if (url.pathname === "/label.js") return send(200, script, "text/javascript; charset=utf-8");
      if (url.pathname === "/play.js") return send(200, playScript, "text/javascript; charset=utf-8");
      if (url.pathname === "/sound.js") return send(200, soundScript, "text/javascript; charset=utf-8");
      if (a !== "api") return send(404, { error: "not found" });
      const L = langOf(url);
      if (!L) return send(404, { error: "no such language" });
      const { lang, byId } = L;
      const { labels, o } = state(L);
      if (b === "clips" && !id) {
        const out = new Set(o.excluded.map((x) => x.clip));
        const order = (c) => keyOf(SEED, lang, `order:${c}`);
        const clips = o.called.sort((x, y) => (order(x) < order(y) ? -1 : 1)).map((c) => ({ id: c, words: byId.get(c).words, state: out.has(c) ? "excluded" : labels.has(c) ? "saved" : "todo" }));
        const live = clips.filter((c) => c.state !== "excluded");
        const labelled = live.filter((c) => c.state === "saved").reduce((s, c) => s + c.words, 0);
        return send(200, { lang, langs, clips, next: o.next, measurable: o.measurable, progress: { labelled, total: live.reduce((s, c) => s + c.words, 0) } });
      }
      if (!ID.test(id ?? "") || !byId.has(id) || !o.called.includes(id)) return send(404, { error: "no such clip" });
      if (b === "clip") {
        const clip = { id, words: wordsOf(byId.get(id).text) };
        if (labels.has(id)) {
          clip.saved = labels.get(id).words; // the owner's own times, on reopening; never a seed's
          clip.savedSeed = labels.get(id).seed ?? null;
        } else {
          // Not saved yet: the clip's MFA seed, if Lane E committed a valid one, as starting marks.
          const seed = readSeed(root, L.lang, byId.get(id));
          if (seed) clip.seed = { source: seed.source, words: seed.words.map((w) => ("startMs" in w ? { startMs: w.startMs, endMs: w.endMs } : {})) };
        }
        return send(200, clip);
      }
      if (b === "audio" && files.has(id)) {
        const f = files.get(id);
        return send(200, readFileSync(f), TYPES[f.slice(f.lastIndexOf("."))] ?? "application/octet-stream");
      }
      return send(404, { error: "not found" });
    }
    if (req.method !== "POST" || a !== "api" || b !== "label") return send(405, { error: "method" });
    if (req.headers.origin !== hosts.get(host)) return send(403, { error: "origin" });
    const L = langOf(url);
    if (!L) return send(404, { error: "no such language" });
    const { entry, byId, labelDir } = L;
    if (!/^application\/json(;|$)/.test(req.headers["content-type"] ?? "")) return send(415, { error: "a save is JSON" });
    const chunks = [];
    let size = 0;
    let over = false;
    req.on("data", (c) => {
      size += c.length;
      if (size > MAX_BODY) over = true;
      else chunks.push(c);
    });
    req.on("end", () => {
      try {
        save();
      } catch (e) {
        send(500, { error: String(e?.message ?? e) });
      }
    });
    function save() {
      if (over) return send(413, { error: "too large" });
      if (!ID.test(id ?? "") || !byId.has(id)) return send(404, { error: `no such ${L.lang} clip in clips.json` });
      if (!state(L).o.called.includes(id)) return send(409, { error: `${id} is a reserve clip, not called up by any exclusion yet` });
      let body;
      try {
        body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
      } catch {
        return send(400, { errors: ["the body is not JSON"] });
      }
      // The seed the marks started from. A saved clip's marks start from its saved label, so a
      // re-save keeps that label's seed. An unsaved clip names an MFA source (the schema checks
      // its form): a draft keeps the seed it started from even if the seed file changed since.
      const labels = saved(L);
      const seed = body?.seed ?? null;
      if (labels.has(id) && seed !== (labels.get(id).seed ?? null)) return send(400, { errors: [`${id} is saved with seed ${JSON.stringify(labels.get(id).seed ?? null)}; a re-save keeps it`] });
      const label = { clip: id, words: body?.words, labeller: LABELLER, tool: TOOL, toolVersion, date: today(), seed };
      const errors = validateLabel(label, byId.get(id));
      if (errors.length) return send(400, { errors });
      // A judgement is final once its replacement is labelled: a re-save that would drop an
      // already labelled clip out of the set is refused.
      const after = outcome(entry, new Map(labels).set(id, label));
      const dropped = [...labels.keys()].filter((x) => x !== id && !after.called.includes(x));
      if (dropped.length) return send(409, { error: `this save would drop ${dropped.join(", ")}, already labelled, out of the set; a clip's judgement is final once its replacement is labelled` });
      mkdirSync(labelDir, { recursive: true });
      const dest = join(labelDir, `${id}.json`);
      writeFileSync(`${dest}.tmp`, `${JSON.stringify(label, null, 2)}\n`);
      renameSync(`${dest}.tmp`, dest);
      const { o } = state(L);
      return send(200, { saved: id, next: o.next });
    }
  }
  /** The request's language: `?lang=`, else the first one served; undefined if not served. */
  function langOf(url) {
    return byLang.get(url.searchParams.get("lang") ?? langs[0]);
  }
  return new Promise((resolve, reject) => {
    server.on("error", reject);
    server.listen(port, "127.0.0.1", () => {
      bound = server.address().port;
      hosts.set(`127.0.0.1:${bound}`, `http://127.0.0.1:${bound}`);
      if (pub) hosts.set(pub.host, pub.origin);
      resolve({
        address: server.address().address,
        port: bound,
        token,
        url: `http://127.0.0.1:${bound}/?token=${token}`,
        publicUrl: pub ? `${pub.origin}/?token=${token}` : undefined,
        close: () => new Promise((r) => server.close(r)),
      });
    });
  });
}

/** A flag's value; a flag with no value (last, or followed by another flag) is an error. */
function arg(argv, flag) {
  const i = argv.indexOf(flag);
  if (i === -1) return undefined;
  const v = argv[i + 1];
  if (v === undefined || v.startsWith("--")) throw new Error(`${flag} needs a value`);
  return v;
}

/** The tool's commit, recorded in every label (`toolVersion`); `-dirty` if the tool is edited. */
function toolCommit(root) {
  try {
    const sha = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
    const dirty = execFileSync("git", ["status", "--porcelain", "--", "scripts/speech-label", "scripts/speech-labels.mjs"], { cwd: root, encoding: "utf8" }).trim();
    return dirty ? `${sha}-dirty` : sha;
  } catch {
    return "unknown";
  }
}

const USAGE = "usage: serve.mjs --langs <lang,...> | --lang <lang> [--cache <dir>] [--port <n>] [--token-file <path>] [--public-origin https://<host>[:<port>]]";

/** The command line, checked. */
export function options(argv, env = {}) {
  const root = arg(argv, "--root") ?? process.cwd();
  const one = arg(argv, "--lang");
  const many = arg(argv, "--langs");
  if (one === undefined && many === undefined) throw new Error(USAGE);
  if (one !== undefined && many !== undefined) throw new Error("give --lang or --langs, not both");
  const langs = (many ?? one).split(",").map((l) => l.trim()).filter(Boolean);
  if (!langs.length) throw new Error(USAGE);
  for (const l of langs) if (!LANG.test(l)) throw new Error(`${JSON.stringify(l)} is not a language tag`);
  if (new Set(langs).size !== langs.length) throw new Error("a language is listed twice");
  const port = Number(arg(argv, "--port") ?? 0);
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error(`--port ${arg(argv, "--port")} is not a port`);
  return {
    root,
    langs,
    port,
    cacheDir: arg(argv, "--cache") ?? env.FIN_SPEECH_FIXTURES ?? join(root, ".cache/speech-fixtures"),
    tokenFile: arg(argv, "--token-file"),
    publicOrigin: arg(argv, "--public-origin"),
  };
}

export async function main(argv = process.argv.slice(2), env = process.env) {
  const { root, langs, port, cacheDir, tokenFile, publicOrigin } = options(argv, env);
  if (publicOrigin !== undefined) parseOrigin(publicOrigin); // before any download
  const token = tokenFile === undefined ? undefined : loadToken(tokenFile);
  const doc = readClips(root);
  const lists = readLists(root);
  lists.fixtures = { fixtures: langs.flatMap((l) => clipFixtures(doc, l).fixtures) };
  console.log(`fetching and checking ${lists.fixtures.fixtures.length} clips of ${langs.join(", ")} in ${cacheDir} …`);
  const ids = lists.fixtures.fixtures.map((f) => f.id);
  if (new Set(ids).size !== ids.length) throw new Error("a clip id is listed under two languages in clips.json");
  const files = new Map((await fetchFixtures(lists, { cacheDir })).map((f) => [f.id, f.path]));
  const s = await startServer({ root, langs, doc, files, token, publicOrigin, toolVersion: toolCommit(root), port });
  // With a token file the token stays out of the log (a service's log is read by more people than
  // the file is): the link is printed without it.
  const shown = (u) => (tokenFile === undefined ? u : `${u.replace(/\?token=.*$/, "")}?token=<the token in ${tokenFile}>`);
  console.log(`labelling ${langs.join(", ")}: open ${shown(s.publicUrl ?? s.url)}`);
  if (s.publicUrl) console.log(`(on this machine also ${shown(s.url)})`);
  console.log(`saves go to testdata/speech-gate/labels/<lang>/; stop with Ctrl-C`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`speech-label: ${err.message}`);
    process.exitCode = 1;
  });
}
