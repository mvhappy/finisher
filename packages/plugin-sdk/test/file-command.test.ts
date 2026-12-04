// The SDK's file command entry (plan 8L Task 3) against a fake host over real stdio: `hello`
// names `plugin.file` v1, a handler reads `in/<name>`, writes its declared outputs to `out/`
// and answers the `FileResult` of its run's direction, checked before the answer. The cases are
// `crates/fin-plugin-sdk/tests/file_command.rs`'s: both SDKs, one behaviour.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { blake3Hex, MODEL_FLOOR, MODEL_SCHEMA, rootEnvName } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
import { receiptUrlOk } from "../src/file-command-io.ts";
import { FakeHost } from "./fake-host.ts";

const VTT = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";

let tmp: string;
let plugin: string;
let probe: string;
const hosts: FakeHost[] = [];

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sdk-file-")));
  plugin = join(tmp, "pkg", "file.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "file-plugin.ts"), outfile: plugin });
  probe = join(tmp, "pkg", "probe.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "probe-plugin.ts"), outfile: probe });
});

afterEach(() => {
  for (const h of hosts.splice(0)) h.kill();
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

let n = 0;
type Dirs = { readonly root: string; readonly input: string; readonly output: string; readonly tmp: string };

function jobDirs(): Dirs {
  const root = join(tmp, `job-${++n}`);
  const d = { root, input: join(root, "in"), output: join(root, "out"), tmp: join(root, "tmp") };
  mkdirSync(d.input, { recursive: true });
  mkdirSync(d.output, { recursive: true });
  mkdirSync(d.tmp, { recursive: true });
  return d;
}

const input = (text: string) => ({ name: "talk.vtt", mediaType: "text/vtt", bytes: Buffer.byteLength(text), blake3: blake3Hex(Buffer.from(text)) });
const snapshot = { project: "p1", branch: "main", rev: 3, held: "h1" };

function runOf(command: string, direction: "import" | "export" | "publish"): Record<string, unknown> {
  const run: Record<string, unknown> = { command, direction, args: {} };
  if (direction !== "export") run.input = input(VTT);
  if (direction !== "publish") run.snapshot = snapshot;
  return run;
}

function start(d: Dirs, main = plugin): FakeHost {
  const h = new FakeHost([main], { [rootEnvName("in")!]: d.input, [rootEnvName("out")!]: d.output, [rootEnvName("tmp")!]: d.tmp });
  hosts.push(h);
  return h;
}

function fileJob(h: FakeHost, run: Record<string, unknown>, features: string[] = []): void {
  const extra = {
    hostApi: "1.6.0",
    plugin: { id: "@test/files", version: "0.1.0" },
    grants: [],
    handles: { in: { kind: "dir", access: "read" }, out: { kind: "dir", access: "readWrite" }, tmp: { kind: "dir", access: "readWrite" } },
    locale: "en",
    limits: { timeoutS: 600, messageBytes: 1 << 20, pageBytes: 768_000 },
    features,
  };
  h.start({ id: "j1", kind: "plugin.file", kindVersion: 1, attempt: 1, params: run, extra } as never, 5000, [
    { name: "in/", handle: "in", path: "", mode: "read" },
    { name: "out/", handle: "out", path: "", mode: "write" },
  ]);
}

async function runOne(d: Dirs, run: Record<string, unknown>, features: string[] = [], setup?: (h: FakeHost) => void) {
  const h = start(d);
  setup?.(h);
  fileJob(h, run, features);
  const end = (await h.outcome("j1")) as unknown as { t: string; value?: unknown; error?: { code: string; message: string; details?: Record<string, unknown> } };
  expect(await h.exited).toBe(0);
  expect(h.problems).toEqual([]);
  if (setup === undefined) expect(h.got.filter((m) => m.t === "call")).toEqual([]);
  return end;
}

describe("a file command plugin", () => {
  test("hello names plugin.file v1; a plugin without file commands refuses the kind", async () => {
    const d = jobDirs();
    expect((await start(d).next()) as unknown).toMatchObject({ t: "hello", kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.file", version: 1 }] });
    const p = start(d, probe);
    expect((await p.next()) as unknown).toMatchObject({ t: "hello", kinds: [{ kind: "plugin.command", version: 1 }] });
    fileJob(p, runOf("export-edl", "export"));
    const end = (await p.outcome("j1")) as unknown as { error: { code: string; details: unknown } };
    expect([end.error.code, end.error.details]).toEqual(["PLUGIN_PROTOCOL", { reason: "kind", kind: "plugin.file", version: 1 }]);
  });

  test("defineFileCommands_dispatches_by_name", async () => {
    const d = jobDirs();
    writeFileSync(join(d.input, "talk.vtt"), VTT);
    const imported = await runOne(d, runOf("import-vtt", "import"));
    expect(imported.value).toMatchObject({ direction: "import", tx: { ops: [] } });
    // As a command's tx is, it is stamped with the model schema.
    expect((imported.value as { tx: { schemaVersion?: number } }).tx.schemaVersion).toBeTypeOf("number");

    const e = jobDirs();
    writeFileSync(join(e.input, "talk.vtt"), VTT);
    const published = await runOne(e, runOf("publish-vtt", "publish"));
    expect(published.value).toEqual({ direction: "publish", receipt: { message: `${Buffer.byteLength(VTT)} bytes` } });
  });

  test("export_writes_through_writeOutput_with_declared_size", async () => {
    const d = jobDirs();
    const end = await runOne(d, runOf("export-edl", "export"));
    expect(end.value).toEqual({
      direction: "export",
      files: [
        { name: "cut.edl", mediaType: "text/x-edl", bytes: 11 },
        { name: "Cut-2.EDL", mediaType: "text/x-edl", bytes: 11 },
      ],
    });
    expect(readFileSync(join(d.output, "cut.edl"), "utf8")).toBe("TITLE: cut\n");
    expect(readFileSync(join(d.output, "Cut-2.EDL"), "utf8")).toBe("TITLE: two\n");
  });

  test("unknown_command_is_plugin_error", async () => {
    const end = await runOne(jobDirs(), runOf("missing", "export"));
    expect([end.t, end.error?.code, end.error?.details]).toEqual(["error", "PLUGIN_PROTOCOL", { reason: "unknownFileCommand", command: "missing" }]);
  });

  test("the input is checked against its run", async () => {
    const d = jobDirs();
    writeFileSync(join(d.input, "talk.vtt"), `${VTT}more`);
    let end = await runOne(d, runOf("import-vtt", "import"));
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_PROTOCOL", "size"]);

    // A file short of its declared size is refused too (the read's own cap only stops a larger one).
    const short = jobDirs();
    writeFileSync(join(short.input, "talk.vtt"), VTT.slice(0, -1));
    end = await runOne(short, runOf("import-vtt", "import"));
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_PROTOCOL", "size"]);

    const run = runOf("import-vtt", "import");
    delete run.input;
    end = await runOne(jobDirs(), run);
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_PROTOCOL", "params"]);
  });

  test("results and outputs are checked before the answer", async () => {
    const d = jobDirs();
    let end = await runOne(d, runOf("wrong-direction", "export"));
    expect([end.error?.code, end.error?.details?.rule]).toEqual(["PLUGIN_OUTPUT_INVALID", "direction"]);
    end = await runOne(d, runOf("empty-export", "export"));
    expect([end.error?.code, end.error?.details?.rule]).toEqual(["PLUGIN_OUTPUT_INVALID", "files"]);
    end = await runOne(d, runOf("bad-name", "export"));
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_OUTPUT_INVALID", "name"]);
    // `../x.edl` would land in the job's root, beside `in/` and `out/`: nothing was written.
    expect(existsSync(join(d.root, "x.edl"))).toBe(false);
    expect(readdirSync(d.output)).toEqual([]);
    // An extension that is not the type's is the host's check (it holds the media-type table).
  });

  test("an export's files and a receipt are checked: duplicates, count, total size, a negative size, the receipt's text", async () => {
    const d = jobDirs();
    let end = await runOne(d, runOf("duplicate", "export"));
    expect([end.error?.code, end.error?.details]).toEqual(["FILE_OUTPUT_INVALID", { file: "CUT.edl", reason: "duplicate" }]);
    end = await runOne(d, runOf("many-files", "export"));
    expect([end.error?.code, end.error?.details]).toEqual(["FILE_OUTPUT_INVALID", { file: "f16.edl", reason: "tooMany" }]);
    end = await runOne(d, runOf("too-large", "export"));
    expect([end.error?.code, end.error?.details]).toEqual(["FILE_OUTPUT_INVALID", { file: "b.edl", reason: "tooLarge" }]);
    end = await runOne(d, runOf("negative-bytes", "export"));
    expect([end.error?.code, end.error?.details]).toEqual(["FILE_OUTPUT_INVALID", { file: "a.edl", reason: "tooLarge" }]);
    end = await runOne(d, runOf("long-receipt", "publish"));
    expect([end.error?.code, end.error?.details]).toEqual(["PLUGIN_OUTPUT_INVALID", { reason: "schema", rule: "receipt" }]);
  });

  test("a receipt's url is an https:// link and the receipt an object: script, file and data urls and an array are refused", async () => {
    const d = jobDirs();
    let end = await runOne(d, runOf("script-receipt", "publish"));
    expect([end.error?.code, end.error?.details]).toEqual(["PLUGIN_OUTPUT_INVALID", { reason: "schema", rule: "receiptUrl" }]);
    expect(end.error?.message).not.toContain("javascript");
    end = await runOne(d, runOf("array-receipt", "publish"));
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_PROTOCOL", "badResult"]);
    end = await runOne(d, runOf("date-receipt", "publish"));
    expect([end.error?.code, end.error?.details]).toEqual(["PLUGIN_OUTPUT_INVALID", { reason: "schema", rule: "receipt" }]);
    end = await runOne(d, runOf("extra-receipt", "publish"));
    expect([end.error?.code, end.error?.details]).toEqual(["PLUGIN_OUTPUT_INVALID", { reason: "schema", rule: "receipt" }]);
    end = await runOne(d, runOf("https-receipt", "publish"));
    expect(end.value).toEqual({ direction: "publish", receipt: { url: "https://example.com/v/1", id: "1" } });
    for (const url of ["javascript:alert(1)", "file:///etc/passwd", "data:text/html,x", "http://example.com", "HTTPS://example.com", "https://", "https:///p", "https://a b", "https://a\\b", "https://a\n", "https://:", "https://:443/p", "https://a:x", "https://a:65536", "https://user@example.com", "https://example.com/\uFEFF", "https://example.com/\u202Egpj.exe", "https://[::1", "https://[::1]x", "https://a]b", "https://[not-ip]/", "https://%/", "https://[]/", "https://example.com/\u061Cx", "https://exam\u00ADple.com", "https://example.com/\u{E0041}", "https://a:1:2", ""]) {
      expect(receiptUrlOk(url), url).toBe(false);
    }
    for (const url of ["https://example.com", "https://example.com/v/1?x=1#y", "https://例え.jp/動画", "https://example.com:8443/v", "https://[::1]:443/v"]) expect(receiptUrlOk(url), url).toBe(true);
  });

  test("an import's tx floor goes only to a host that reads it", async () => {
    const txOf = async (features: string[], command = "import-vtt") => {
      const d = jobDirs();
      writeFileSync(join(d.input, "talk.vtt"), VTT);
      return ((await runOne(d, runOf(command, "import"), features)).value as { tx: { schemaVersion?: number; minSchemaVersion?: number } }).tx;
    };
    const withFloor = await txOf(["wire:tx.minSchemaVersion"]);
    expect([withFloor.schemaVersion, withFloor.minSchemaVersion]).toEqual([MODEL_SCHEMA, MODEL_FLOOR]);
    const without = await txOf([]);
    expect(without.schemaVersion).toBe(MODEL_SCHEMA);
    expect("minSchemaVersion" in without).toBe(false);
    // A floor the handler names is kept for a host that reads it and dropped for one that does not
    // (this build's own floor is none yet, so the default above cannot tell).
    expect((await txOf(["wire:tx.minSchemaVersion"], "import-floor")).minSchemaVersion).toBe(1);
    expect("minSchemaVersion" in (await txOf([], "import-floor"))).toBe(false);
  });

  test("snapshot pages are pinned to the run's rev", async () => {
    const pages = (rev: number) => (h: FakeHost) => {
      h.calls["project.snapshot"] = (p: { page?: number }) => ({ bytesB64: Buffer.from("{}").toString("base64"), page: p.page ?? 0, pages: 1, rev });
    };
    const ok = await runOne(jobDirs(), runOf("snapshot-rev", "export"), [], pages(3));
    expect(ok.t).toBe("result");
    const bad = await runOne(jobDirs(), runOf("snapshot-rev", "export"), [], pages(4));
    expect([bad.error?.code, bad.error?.details]).toMatchObject(["PLUGIN_PROTOCOL", { reason: "snapshotRev", expected: 3, got: 4 }]);
  });
});
