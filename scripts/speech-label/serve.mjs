// The labelling tool of 8C Task 23a (our own code, no dependency, never shipped):
//
//   node scripts/speech-label/serve.mjs --lang <lang> [--cache <dir>] [--port <n>]
//
// Fetches the language's clips (drawn and reserve) by hash through speech-fixtures.mjs into the
// local cache, then serves one page on 127.0.0.1 only, behind a per-run random token, that shows
// the reference words in order (never a time: no model output and no alignment exist here) and
// saves `testdata/speech-gate/labels/<lang>/<clip>.json` through the label schema of
// speech-labels.mjs. The half (`select`/`gate`) is not shown, and clips come in key order.
import { execFileSync } from "node:child_process";
import { randomBytes, timingSafeEqual } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { clipFixtures, fetchFixtures, readLists } from "../speech-fixtures.mjs";
import { LABELLER, SEED, TOOL, keyOf, outcome, readClips, readLabels, validateLabel, wordsOf } from "../speech-labels.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ID = /^[A-Za-z0-9._-]+$/;
const MAX_BODY = 256 * 1024;
const TYPES = { ".flac": "audio/flac", ".opus": "audio/ogg", ".mp3": "audio/mpeg" };
const HEADERS = {
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "content-security-policy": "default-src 'self'; media-src 'self' blob:; img-src 'self' data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'",
  "x-frame-options": "DENY",
};

/** Starts the server on 127.0.0.1 (port 0 = any free one). `doc`: clips.json; `files`: Map clip
 * id → its audio in the cache (checked by hash before this is called). */
export function startServer({ root, lang, doc, files, toolVersion = "unknown", port = 0, today = () => new Date().toISOString().slice(0, 10) }) {
  const entry = doc.languages?.[lang];
  if (!entry?.clips?.length) throw new Error(`clips.json has no clips for ${lang}`);
  const byId = new Map(entry.clips.map((c) => [c.id, c]));
  const token = randomBytes(32).toString("hex");
  const tokenBuf = Buffer.from(token);
  const labelDir = join(root, "testdata/speech-gate/labels", lang);
  const page = readFileSync(join(HERE, "index.html"), "utf8").replaceAll("__TOKEN__", token);
  const script = readFileSync(join(HERE, "label.js"));

  const saved = () => {
    const valid = new Map();
    for (const [id, l] of readLabels(root).get(lang) ?? []) if (byId.has(id) && l && !validateLabel(l, byId.get(id)).length) valid.set(id, l);
    return valid;
  };
  const state = () => {
    const labels = saved();
    return { labels, o: outcome(entry, labels) };
  };

  let bound = port;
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
    if (req.headers.host !== `127.0.0.1:${bound}`) return send(403, { error: "host" });
    const [, a, b, id] = url.pathname.split("/");
    if (req.method === "GET") {
      if (url.pathname === "/") return send(200, page, "text/html; charset=utf-8");
      if (url.pathname === "/label.js") return send(200, script, "text/javascript; charset=utf-8");
      if (a !== "api") return send(404, { error: "not found" });
      const { labels, o } = state();
      if (b === "clips" && !id) {
        const out = new Set(o.excluded.map((x) => x.clip));
        const order = (c) => keyOf(SEED, lang, `order:${c}`);
        const clips = o.called.sort((x, y) => (order(x) < order(y) ? -1 : 1)).map((c) => ({ id: c, words: byId.get(c).words, state: out.has(c) ? "excluded" : labels.has(c) ? "saved" : "todo" }));
        const live = clips.filter((c) => c.state !== "excluded");
        const labelled = live.filter((c) => c.state === "saved").reduce((s, c) => s + c.words, 0);
        return send(200, { lang, clips, next: o.next, measurable: o.measurable, progress: { labelled, total: live.reduce((s, c) => s + c.words, 0) } });
      }
      if (!ID.test(id ?? "") || !byId.has(id) || !o.called.includes(id)) return send(404, { error: "no such clip" });
      if (b === "clip") {
        const clip = { id, words: wordsOf(byId.get(id).text) };
        if (labels.has(id)) clip.saved = labels.get(id).words; // the owner's own times, on reopening
        return send(200, clip);
      }
      if (b === "audio" && files.has(id)) {
        const f = files.get(id);
        return send(200, readFileSync(f), TYPES[f.slice(f.lastIndexOf("."))] ?? "application/octet-stream");
      }
      return send(404, { error: "not found" });
    }
    if (req.method !== "POST" || a !== "api" || b !== "label") return send(405, { error: "method" });
    if (req.headers.origin !== `http://127.0.0.1:${bound}`) return send(403, { error: "origin" });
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
      if (!ID.test(id ?? "") || !byId.has(id)) return send(404, { error: "no such clip in clips.json" });
      if (!state().o.called.includes(id)) return send(409, { error: `${id} is a reserve clip, not called up by any exclusion yet` });
      let body;
      try {
        body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
      } catch {
        return send(400, { errors: ["the body is not JSON"] });
      }
      const label = { clip: id, words: body?.words, labeller: LABELLER, tool: TOOL, toolVersion, date: today() };
      const errors = validateLabel(label, byId.get(id));
      if (errors.length) return send(400, { errors });
      // A judgement is final once its replacement is labelled: a re-save that would drop an
      // already labelled clip out of the set is refused.
      const labels = saved();
      const after = outcome(entry, new Map(labels).set(id, label));
      const dropped = [...labels.keys()].filter((x) => x !== id && !after.called.includes(x));
      if (dropped.length) return send(409, { error: `this save would drop ${dropped.join(", ")}, already labelled, out of the set; a clip's judgement is final once its replacement is labelled` });
      mkdirSync(labelDir, { recursive: true });
      const dest = join(labelDir, `${id}.json`);
      writeFileSync(`${dest}.tmp`, `${JSON.stringify(label, null, 2)}\n`);
      renameSync(`${dest}.tmp`, dest);
      const { o } = state();
      return send(200, { saved: id, next: o.next });
    }
  }
  return new Promise((resolve, reject) => {
    server.on("error", reject);
    server.listen(port, "127.0.0.1", () => {
      bound = server.address().port;
      resolve({
        address: server.address().address,
        port: bound,
        token,
        url: `http://127.0.0.1:${bound}/?token=${token}`,
        close: () => new Promise((r) => server.close(r)),
      });
    });
  });
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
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

export async function main(argv = process.argv.slice(2), env = process.env) {
  const root = arg(argv, "--root") ?? process.cwd();
  const lang = arg(argv, "--lang");
  if (!lang) throw new Error("usage: serve.mjs --lang <lang> [--cache <dir>] [--port <n>]");
  const cacheDir = arg(argv, "--cache") ?? env.FIN_SPEECH_FIXTURES ?? join(root, ".cache/speech-fixtures");
  const doc = readClips(root);
  const lists = readLists(root);
  lists.fixtures = clipFixtures(doc, lang);
  console.log(`fetching and checking ${lists.fixtures.fixtures.length} ${lang} clips in ${cacheDir} …`);
  const files = new Map((await fetchFixtures(lists, { cacheDir })).map((f) => [f.id, f.path]));
  const s = await startServer({ root, lang, doc, files, toolVersion: toolCommit(root), port: Number(arg(argv, "--port") ?? 0) });
  console.log(`labelling ${lang}: open ${s.url}`);
  console.log(`saves go to testdata/speech-gate/labels/${lang}/; stop with Ctrl-C`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`speech-label: ${err.message}`);
    process.exitCode = 1;
  });
}
