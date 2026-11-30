// The SDK's file command entry (plan 8L Task 3) against a fake host over real stdio: `hello`
// names `plugin.file` v1, a handler reads `in/<name>`, writes its declared outputs to `out/`
// and answers the `FileResult` of its run's direction, checked before the answer. The cases are
// `crates/fin-plugin-sdk/tests/file_command.rs`'s: both SDKs, one behaviour.
import { mkdirSync, mkdtempSync, existsSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { blake3Hex, rootEnvName } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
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
type Dirs = { readonly input: string; readonly output: string };

function jobDirs(): Dirs {
  const root = join(tmp, `job-${++n}`);
  const d = { input: join(root, "in"), output: join(root, "out") };
  mkdirSync(d.input, { recursive: true });
  mkdirSync(d.output, { recursive: true });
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
  const h = new FakeHost([main], { [rootEnvName("in")!]: d.input, [rootEnvName("out")!]: d.output, [rootEnvName("tmp")!]: d.input });
  hosts.push(h);
  return h;
}

function fileJob(h: FakeHost, run: Record<string, unknown>): void {
  const extra = {
    hostApi: "1.6.0",
    plugin: { id: "@test/files", version: "0.1.0" },
    grants: [],
    handles: { in: { kind: "dir", access: "read" }, out: { kind: "dir", access: "readWrite" }, tmp: { kind: "dir", access: "readWrite" } },
    locale: "en",
    limits: { timeoutS: 600, messageBytes: 1 << 20, pageBytes: 768_000 },
    features: [],
  };
  h.start({ id: "j1", kind: "plugin.file", kindVersion: 1, attempt: 1, params: run, extra } as never, 5000, [
    { name: "in/", handle: "in", path: "", mode: "read" },
    { name: "out/", handle: "out", path: "", mode: "write" },
  ]);
}

async function runOne(d: Dirs, run: Record<string, unknown>) {
  const h = start(d);
  fileJob(h, run);
  const end = (await h.outcome("j1")) as unknown as { t: string; value?: unknown; error?: { code: string; message: string; details?: Record<string, unknown> } };
  expect(await h.exited).toBe(0);
  expect(h.problems).toEqual([]);
  expect(h.got.filter((m) => m.t === "call")).toEqual([]);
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

    const e = jobDirs();
    writeFileSync(join(e.input, "talk.vtt"), VTT.replace("hello", "HELLO"));
    end = await runOne(e, runOf("import-vtt", "import"));
    expect([end.error?.code, end.error?.details?.reason]).toEqual(["PLUGIN_PROTOCOL", "hash"]);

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
    expect(existsSync(join(d.output, "x.edl"))).toBe(false);
    // An extension that is not the type's is the host's check (it holds the media-type table).
  });
});
