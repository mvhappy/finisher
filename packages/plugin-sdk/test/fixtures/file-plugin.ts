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
  "empty-export": () => ({ direction: "export", files: [] }),
});
