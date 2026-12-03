// A test plugin of file commands (plan 8L Task 3), bundled by the tests with tools/bundle.mjs:
// the handlers of `crates/fin-plugin-sdk/tests/file_command.rs`.
import { defineFileCommands, type FileCall, type Host } from "../../src/index.ts";

const VTT = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";

defineFileCommands({
  "import-vtt": (call: FileCall, host: Host) => {
    const text = call.readInput(host);
    if (Buffer.from(text).toString("utf8") !== VTT) throw new Error("the input is not the staged file");
    return { direction: "import", tx: { ops: [] } };
  },
  // A tx that names a floor: the SDK passes it on only to a host that reads one.
  "import-floor": () => ({ direction: "import", tx: { ops: [], minSchemaVersion: 1 } }),
  "export-edl": (call: FileCall, host: Host) => ({
    direction: "export",
    files: [call.writeOutput(host, "cut.edl", "text/x-edl", "TITLE: cut\n"), call.writeOutput(host, "Cut-2.EDL", "text/x-edl", "TITLE: two\n")],
  }),
  "publish-vtt": (call: FileCall, host: Host) => ({ direction: "publish", receipt: { message: `${call.readInput(host).length} bytes` } }),
  "wrong-direction": () => ({ direction: "publish", receipt: {} }),
  "bad-name": (call: FileCall, host: Host) => {
    call.writeOutput(host, "../x.edl", "text/x-edl", "x");
    return { direction: "export", files: [] };
  },
  "snapshot-rev": async (call: FileCall, host: Host) => {
    await host.snapshot();
    return { direction: "export", files: [call.writeOutput(host, "cut.edl", "text/x-edl", "x")] };
  },
  // Answers a result the handler builds by hand, to reach the SDK's checks of its shape.
  "many-files": (call: FileCall, host: Host) => ({ direction: "export", files: Array.from({ length: 17 }, (_, i) => call.writeOutput(host, `f${i}.edl`, "text/x-edl", "x")) }),
  duplicate: (call: FileCall, host: Host) => ({ direction: "export", files: [call.writeOutput(host, "cut.edl", "text/x-edl", "x"), { name: "CUT.edl", mediaType: "text/x-edl", bytes: 1 }] }),
  "too-large": () => ({ direction: "export", files: [{ name: "a.edl", mediaType: "text/x-edl", bytes: 2 ** 29 + 1 }, { name: "b.edl", mediaType: "text/x-edl", bytes: 2 ** 29 }] }),
  "negative-bytes": () => ({ direction: "export", files: [{ name: "a.edl", mediaType: "text/x-edl", bytes: -1 }] }),
  "long-receipt": () => ({ direction: "publish", receipt: { message: "x".repeat(4097) } }),
  "script-receipt": () => ({ direction: "publish", receipt: { url: "javascript:alert(1)" } }),
  "array-receipt": () => ({ direction: "publish", receipt: [] as never }),
  "date-receipt": () => ({ direction: "publish", receipt: new Date(0) as never }),
  "extra-receipt": () => ({ direction: "publish", receipt: { id: "1", token: "t" } as never }),
  "https-receipt": () => ({ direction: "publish", receipt: { url: "https://example.com/v/1", id: "1" } }),
  "empty-export": () => ({ direction: "export", files: [] }),
});
