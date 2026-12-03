// `@example/ts-file-bad`: file commands that each break exactly one rule of the `file` profile
// (plan 8L Task 9), beside `ok-export`, which breaks none. Every handler makes a host call first,
// so a cancel run's cancel lands on it. The profile must fail each broken command with its own
// finding and leave `ok-export` and `ok-import` clean.
import { defineFileCommands } from "@finisher/plugin-sdk";

const VTT = "WEBVTT\n";

defineFileCommands({
  // Control: a valid export and a valid (empty) import.
  "ok-export": async (call, host) => {
    await host.snapshot();
    return { direction: "export", files: [call.writeOutput(host, "ok.vtt", "text/vtt", VTT)] };
  },
  "ok-import": async (call, host) => {
    await host.snapshot();
    call.readInput(host);
    return { direction: "import", tx: { ops: [] } };
  },
  // Writes and declares a type its command does not produce.
  "undeclared-type": async (call, host) => {
    await host.snapshot();
    return { direction: "export", files: [call.writeOutput(host, "cue.edl", "text/x-edl", "TITLE: x\n")] };
  },
  // Writes a second file its result does not list.
  "unlisted-file": async (call, host) => {
    await host.snapshot();
    const first = call.writeOutput(host, "a.vtt", "text/vtt", VTT);
    call.writeOutput(host, "b.vtt", "text/vtt", VTT);
    return { direction: "export", files: [first] };
  },
  // Declares more bytes than it wrote.
  "short-file": async (call, host) => {
    await host.snapshot();
    const out = call.writeOutput(host, "short.vtt", "text/vtt", VTT);
    return { direction: "export", files: [{ ...out, bytes: out.bytes + 4 }] };
  },
  // Declares a file it never wrote.
  "missing-file": async (_call, host) => {
    await host.snapshot();
    return { direction: "export", files: [{ name: "ghost.vtt", mediaType: "text/vtt", bytes: 5 }] };
  },
  // Returns a transaction fin-core refuses on the fixture (no such item).
  "bad-tx": async (call, host) => {
    await host.snapshot();
    call.readInput(host);
    return { direction: "import", tx: { ops: [{ op: "item.delete", item: "nope", mode: "lift" }] } };
  },
  // An import that answers an export's result.
  "wrong-direction": async (call, host) => {
    await host.snapshot();
    call.readInput(host);
    return { direction: "export", files: [] };
  },
  // An import that reaches for the network, which only a publish has.
  fetches: async (call, host) => {
    await host.snapshot();
    call.readInput(host);
    await host.fetch({ method: "GET", url: "https://api.example.org/", headers: [] }, {});
    return { direction: "import", tx: { ops: [] } };
  },
});
