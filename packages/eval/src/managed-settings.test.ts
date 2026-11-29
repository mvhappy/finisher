// The eval server's managed layer (`armNoChildren`, #464, #861): written beside the file and renamed
// over it. On Windows a rename over a file another process holds open (the server reading it at a
// decision, an indexer, antivirus) fails with `EPERM`, so a brief hold is waited out.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { armNoChildren, evalManagedSettings } from "./server.ts";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "eval-managed-"));
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

describe("armNoChildren", () => {
  test("a_file_another_process_holds_open_briefly_is_still_replaced", async () => {
    const file = join(dir, "managed-settings.json");
    writeFileSync(file, "{}\n");
    // Another process opens the file and closes it 300 ms after saying so. On Windows it opens it
    // sharing nothing (`UV_FS_O_EXLOCK`, no `FILE_SHARE_DELETE`), so a rename over it is refused
    // for as long as it is held, whatever the OS's rename semantics.
    const held = `const fs = require("node:fs"); const fd = fs.openSync(${JSON.stringify(file)}, fs.constants.O_RDONLY | (fs.constants.UV_FS_O_EXLOCK ?? 0)); process.stdout.write("held\\n"); setTimeout(() => fs.closeSync(fd), 300);`;
    const holder = spawn(process.execPath, ["-e", held], { stdio: ["ignore", "pipe", "inherit"] });
    const exited = new Promise((r) => holder.once("exit", r));
    await new Promise<void>((r) => holder.stdout.once("data", () => r()));
    const start = performance.now();
    try {
      armNoChildren(dir);
    } finally {
      await exited;
    }
    // On Windows the first rename failed and the hold was waited out: without the retry this throws.
    if (process.platform === "win32") expect(performance.now() - start).toBeGreaterThan(150);
    expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(evalManagedSettings());
    expect(readdirSync(dir)).toEqual(["managed-settings.json"]);
  });
});
