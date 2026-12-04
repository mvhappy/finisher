// 8K Task 16: panel asset serving (first-class spec §5.8, Decided here 3): package files on a
// listener of their own, at `/<hash>.<name>.<publisher>/<path>`, with the exported panel headers.
import { execFileSync } from "node:child_process";
import { createServer, request, type Server } from "node:http";
import { Readable } from "node:stream";
import type { AddressInfo } from "node:net";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, test } from "vitest";
import { PANEL_TABLES, panelHost, panelOrigin } from "@finisher/contracts/panel";
import { makePanelFront } from "../src/http/front.ts";
import { loopbackPolicy } from "../src/http/policy.ts";
import { panelPackages, type ServedPackage, servePanelAsset } from "../src/plugins/ui/panel/assets.ts";
import { frameDocumentHeaders, PANEL_HEADERS } from "../src/plugins/ui/panel/headers.ts";

const WIN = process.platform === "win32";
const HASH_A = "3f9a0c1d2e4b5a69788796a5b4c3d2e1f00112233445566778899aabbccddeef";
const HASH_B = "c0ffee00112233445566778899aabbccddeeff00112233445566778899aabbcc";

const cleanup: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanup.splice(0).reverse()) await c();
});

function packageDir(files: Record<string, string>): string {
  const dir = mkdtempSync(join(tmpdir(), "fin-panel-"));
  cleanup.push(() => rmSync(dir, { recursive: true, force: true }));
  for (const [rel, text] of Object.entries(files)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), text);
  }
  return dir;
}

interface Got {
  status: number;
  headers: Record<string, string | string[] | undefined>;
  body: string;
}

async function listen(installed: () => ServedPackage[]) {
  let port = 0;
  const server: Server = createServer(makePanelFront((m, p) => servePanelAsset(panelPackages(installed), m, p), loopbackPolicy(() => port, () => [])));
  cleanup.push(() => new Promise<void>((r) => server.close(() => r())));
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  port = (server.address() as AddressInfo).port;
  const get = (path: string, opts: { method?: string; host?: string; origin?: string } = {}) =>
    new Promise<Got>((resolve, reject) => {
      const req = request(
        { host: "127.0.0.1", port, path, method: opts.method ?? "GET", headers: { Host: opts.host ?? `127.0.0.1:${port}`, ...(opts.origin === undefined ? {} : { Origin: opts.origin }) } },
        (res) => {
          let body = "";
          res.setEncoding("utf8");
          res.on("data", (c: string) => (body += c));
          res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body }));
        },
      );
      req.on("error", reject);
      req.end();
    });
  return { port, get };
}

const A_FILES = { "plugin.json": "{}", "ui/panel.html": "<!doctype html><p>A</p>", "ui/app.js": "export {}", "ui/style.css": "p{}", "run.sh": "#!/bin/sh" };

test("finisherd_headers_match_golden_table", async () => {
  const dir = packageDir(A_FILES);
  const { get } = await listen(() => [{ id: "@acme/storyboard", treeHash: HASH_A, dir }]);
  const got = await get(`/${panelHost({ id: "@acme/storyboard", treeHash: HASH_A })}/ui/panel.html`);
  expect(got.status).toBe(200);
  expect(got.body).toBe("<!doctype html><p>A</p>");
  expect(got.headers["content-type"]).toBe("text/html; charset=utf-8");
  // Every row of the exported table, exactly: read from it, never a copy.
  for (const row of PANEL_TABLES.panelHeaders) expect(got.headers[row.name.toLowerCase()], row.name).toBe(row.value);
  expect(got.headers["content-security-policy"]).toContain("frame-ancestors fin-frame://shell");
  expect(got.headers["x-content-type-options"]).toBe("nosniff");
  expect(got.headers["x-dns-prefetch-control"]).toBe("off");
  expect(got.headers["set-cookie"]).toBeUndefined();
  expect(Object.keys(PANEL_HEADERS)).toEqual(PANEL_TABLES.panelHeaders.map((r) => r.name));
  // The frame document's headers name the instance's package origin in `frame-src`, nothing else.
  const origin = panelOrigin({ id: "@acme/storyboard", treeHash: HASH_A })!;
  const frame = frameDocumentHeaders({ id: "@acme/storyboard", treeHash: HASH_A })["Content-Security-Policy"]!;
  expect(frame).toContain(`frame-src ${origin};`);
  expect(frame).not.toContain(PANEL_TABLES.framePanelOriginToken);
  // A refusal carries the panel headers too.
  const missing = await get(`/${panelHost({ id: "@acme/storyboard", treeHash: HASH_A })}/ui/missing.html`);
  expect(missing.status).toBe(404);
  expect(missing.headers["content-security-policy"]).toBe(PANEL_HEADERS["Content-Security-Policy"]);
});

test("url_carries_package_hash_one_origin_per_package", async () => {
  const a = packageDir(A_FILES);
  const b = packageDir({ "ui/panel.html": "<p>B</p>" });
  const { get } = await listen(() => [
    { id: "@acme/storyboard", treeHash: HASH_A, dir: a },
    { id: "@other/tool", treeHash: HASH_B, dir: b },
  ]);
  const hostA = panelHost({ id: "@acme/storyboard", treeHash: HASH_A })!;
  const hostB = panelHost({ id: "@other/tool", treeHash: HASH_B })!;
  expect(hostA).not.toBe(hostB);
  expect((await get(`/${hostA}/ui/panel.html`)).body).toBe("<!doctype html><p>A</p>");
  expect((await get(`/${hostB}/ui/panel.html`)).body).toBe("<p>B</p>");
  // B's file is not reachable under A's origin, nor by the scoped id spelled as a host.
  expect((await get(`/${hostA}/../${hostB}/ui/panel.html`)).status).toBe(404);
  expect((await get("/@acme/storyboard/ui/panel.html")).status).toBe(404);
  expect((await get("/storyboard.acme/ui/panel.html")).status).toBe(404);
});

test("no_cross_version_cache", async () => {
  const v1 = packageDir({ "ui/panel.html": "<p>v1</p>" });
  const v2 = packageDir({ "ui/panel.html": "<p>v2</p>" });
  let installed: ServedPackage[] = [{ id: "@acme/storyboard", treeHash: HASH_A, dir: v1 }];
  const { get } = await listen(() => installed);
  const old = `/${panelHost({ id: "@acme/storyboard", treeHash: HASH_A })}/ui/panel.html`;
  const first = await get(old);
  expect(first.body).toBe("<p>v1</p>");
  expect(first.headers["cache-control"]).toBe("no-store");
  expect(first.headers.etag).toBeUndefined();
  expect(first.headers["last-modified"]).toBeUndefined();
  // An update moves the package to a new hash: the old origin is gone, the new one serves v2.
  installed = [{ id: "@acme/storyboard", treeHash: HASH_B, dir: v2 }];
  expect((await get(old)).status).toBe(404);
  expect((await get(`/${panelHost({ id: "@acme/storyboard", treeHash: HASH_B })}/ui/panel.html`)).body).toBe("<p>v2</p>");
});

test("only_package_files_served", async () => {
  const outside = packageDir({ "secret.js": "secret" });
  const dir = packageDir({ ...A_FILES, "_finisher/base/v1.css": "shadow" });
  // A file symlink needs SeCreateSymbolicLinkPrivilege on Windows (elevation or Developer Mode):
  // skipped there with a notice; folder links are junctions, which need none.
  let fileLink = true;
  try {
    symlinkSync(join(outside, "secret.js"), join(dir, "ui", "link.js"));
  } catch (e) {
    if (!WIN || (e as NodeJS.ErrnoException).code !== "EPERM") throw e;
    fileLink = false;
    console.warn("plugin-ui-assets.test: cannot create file symlinks here (non-elevated Windows); skipping the symlinked-file case");
  }
  symlinkSync(outside, join(dir, "ui", "linked"), WIN ? "junction" : "dir");
  const { get, port } = await listen(() => [{ id: "@acme/storyboard", treeHash: HASH_A, dir }]);
  const h = panelHost({ id: "@acme/storyboard", treeHash: HASH_A })!;
  expect((await get(`/${h}/ui/app.js`)).headers["content-type"]).toBe("text/javascript; charset=utf-8");
  expect((await get(`/${h}/ui/app.js`, { method: "HEAD" })).status).toBe(200);
  for (const path of [
    ...(fileLink ? [`/${h}/ui/link.js`] : []), // a symbolic link to a file
    `/${h}/ui/linked/secret.js`, // through a linked folder
    `/${h}/ui/../../secret.js`, // traversal
    `/${h}/ui/%2e%2e/%2e%2e/secret.js`,
    `/${h}/ui%2fapp.js`,
    `/${h}/ui\\app.js`,
    `/${h}/./ui/app.js`,
    `/${h}/ui//app.js`,
    `/${h}/run.sh`, // not in the media-type table
    `/${h}/ui/`, // a folder
    `/${h}/ui`,
    `/${h}`,
    `/${h}/_finisher/base/v1.css`, // the host stylesheet: reserved, 404 until sub-project 9
    `/${h}/%5ffinisher/base/v1.css`, // the reserved prefix, encoded
    `/${h}/_FINISHER/base/v1.css`, // and in another case (a case-insensitive file system)
    `/${h}/ui/missing.js`,
  ]) {
    expect((await get(path)).status, path).toBe(404);
  }
  expect(PANEL_TABLES.hostStylesheetPath.startsWith(PANEL_TABLES.hostReservedPrefix)).toBe(true);
  expect((await get(`/${h}/ui/app.js`, { method: "POST" })).status).toBe(405);
  // Host must be the listener's own (DNS rebinding), and no web page reads this listener.
  expect((await get(`/${h}/ui/app.js`, { host: `evil.example:${port}` })).status).toBe(403);
  expect((await get(`/${h}/ui/app.js`, { origin: `http://127.0.0.1:${port}` })).status).toBe(403);
});

test("package_folder_reached_through_a_link_refused", async () => {
  const real = packageDir(A_FILES);
  const holder = packageDir({});
  const linked = join(holder, "linked-package");
  symlinkSync(real, linked, WIN ? "junction" : "dir");
  const { get } = await listen(() => [{ id: "@acme/storyboard", treeHash: HASH_A, dir: linked }]);
  expect((await get(`/${panelHost({ id: "@acme/storyboard", treeHash: HASH_A })}/ui/panel.html`)).status).toBe(404);
});

test.skipIf(process.platform === "win32")("special_file_refused_without_blocking", async () => {
  const dir = packageDir(A_FILES);
  execFileSync("mkfifo", [join(dir, "ui", "pipe.js")]);
  const { get } = await listen(() => [{ id: "@acme/storyboard", treeHash: HASH_A, dir }]);
  expect((await get(`/${panelHost({ id: "@acme/storyboard", treeHash: HASH_A })}/ui/pipe.js`)).status).toBe(404);
});

/** A body that never ends, whose teardown fails (an unhandled stream error fails the run). */
function endlessBody(): { body: Readable; closed: Promise<void> } {
  const body = new Readable({
    read() {},
    destroy(_e, cb) {
      cb(new Error("teardown"));
    },
  });
  const closed = new Promise<void>((r) => body.once("close", () => r()));
  return { body, closed };
}

async function panelServer(serve: Parameters<typeof makePanelFront>[0]) {
  let port = 0;
  let responseClosed: () => void = () => {};
  const closed = new Promise<void>((r) => (responseClosed = r));
  const server = createServer(makePanelFront(serve, loopbackPolicy(() => port, () => [])));
  server.on("request", (_q, res) => res.once("close", () => responseClosed()));
  cleanup.push(() => new Promise<void>((r) => server.close(() => r())));
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  port = (server.address() as AddressInfo).port;
  return { port, responseClosed: closed };
}

test("client_gone_destroys_the_file_stream", async () => {
  // The client leaves mid-answer: the stream must not stay open.
  const made = endlessBody();
  made.body.push("x".repeat(64 * 1024));
  const { port } = await panelServer(async () => ({ status: 200, headers: { ...PANEL_HEADERS }, body: made.body }));
  const req = request({ host: "127.0.0.1", port, path: "/h/ui/app.js", headers: { Host: `127.0.0.1:${port}` } }, (res) => {
    res.once("data", () => req.destroy());
  });
  req.on("error", () => {});
  req.end();
  await made.closed;
  expect(made.body.destroyed).toBe(true);
});

test("client_gone_before_the_answer_destroys_it", async () => {
  // The lookup is still running when the client leaves: the stream it then returns is destroyed.
  let release: () => void = () => {};
  const ready = new Promise<void>((r) => (release = r));
  let entered: () => void = () => {};
  const lookup = new Promise<void>((r) => (entered = r));
  const made = endlessBody();
  const { port, responseClosed } = await panelServer(async () => {
    entered();
    await ready;
    return { status: 200, headers: { ...PANEL_HEADERS }, body: made.body };
  });
  const req = request({ host: "127.0.0.1", port, path: "/h/ui/app.js", headers: { Host: `127.0.0.1:${port}` } });
  req.on("error", () => {});
  req.end();
  await lookup;
  req.destroy();
  await responseClosed;
  release();
  await made.closed;
  expect(made.body.destroyed).toBe(true);
});

test("file_reached_only_by_its_exact_name", async () => {
  const dir = packageDir(A_FILES);
  const { get } = await listen(() => [{ id: "@acme/storyboard", treeHash: HASH_A, dir }]);
  const h = panelHost({ id: "@acme/storyboard", treeHash: HASH_A })!;
  expect((await get(`/${h}/ui/app.js`)).status).toBe(200);
  // Another spelling a case-insensitive volume would resolve to the same file is not served.
  for (const alias of [`/${h}/UI/app.js`, `/${h}/ui/APP.js`]) expect((await get(alias)).status, alias).toBe(404);
});
