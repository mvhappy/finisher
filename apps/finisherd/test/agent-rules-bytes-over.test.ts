// `where.bytesOver` measures the bytes a commit adds, the content each `asset.add`'s fingerprint
// names, never the size on disk when the rule looks (#785, `agent/added-bytes.ts`): an agent that
// passes the rule with a small file and swaps in a large one before the commit lands is asked
// (or denied), and a file grown after the decision is not the content the record names.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Principal, type Rule, ruleOf, type Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { fingerprintedSize } from "../src/agent/added-bytes.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import type { PolicyInput } from "../src/chain/policy.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { contentHashOf, fingerprintMatches, sampledFingerprintOf } from "../src/media/asset-url.ts";

const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const AGENT: Principal = { kind: "agent", id: SESSION.id, scopes: ["project.read", "project.write"], projects: ["01P"], branches: ["br1"], human: false };
const rule = (effect: Rule["effect"], bytesOver: number, command = "asset.add"): Rule => ({ id: `user.${effect}`, effect, command, where: { bytesOver }, layer: "user", source: "user", createdAt: 0 });

let dir: string;
beforeEach(() => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "finisher-bytes-over-")));
  mkdirSync(join(dir, "media"));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const decide = (rules: readonly Rule[], ops: readonly unknown[], options = {}) => {
  const projects: ChainProjects = { isOpen: () => true, dirOf: (id) => (id === "01P" ? dir : undefined), resolveBranch: (_, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
  const source: RuleSource = { layers: () => ({ rules, projects: new Map() }) };
  const input: PolicyInput = { tag: "tx.commit", rule: ruleOf("tx.commit"), principal: AGENT, payload: { projectId: "01P", tx: { branch: "br1", ops } }, projects, projectIds: ["01P"] };
  return Effect.runPromise(commandRules(source, { get: (id) => (id === SESSION.id ? SESSION : undefined) }, options)(input));
};

/** Writes `bytes` (filled with `fill`) at `media/<name>` and answers its path. */
const put = (name: string, bytes: number, fill = 7): string => {
  const path = join(dir, "media", name);
  writeFileSync(path, Buffer.alloc(bytes, fill));
  return path;
};

/** fin-probe's `fp2` (or the whole-file `blake3`) of the file at `path`. */
async function fingerprintOf(path: string, tag: "fp2" | "blake3" = "fp2"): Promise<string> {
  const fh = await open(path, "r");
  try {
    const { size } = await fh.stat({ bigint: true });
    return tag === "blake3" ? await contentHashOf(fh, size) : await sampledFingerprintOf(fh, size, 0n, "fp2");
  } finally {
    await fh.close();
  }
}

const add = (name: string, fingerprint: unknown) => ({ op: "asset.add", id: "$a", kind: "media", location: { root: { kind: "project" }, path: `media/${name}` }, fingerprint });
/** An `asset.update` relinking asset `a1` to `media/<name>`. */
const relink = (name: string, fingerprint: unknown) => ({ op: "asset.update", id: "a1", kind: "media", location: { root: { kind: "project" }, path: `media/${name}` }, fingerprint });

describe("where.bytesOver measures the content the commit records (#785)", () => {
  test("a small file whose fingerprint the op carries is its size: the rule does not hold", async () => {
    const fp = await fingerprintOf(put("a.bin", 100));
    expect(await decide([rule("deny", 1000)], [add("a.bin", fp)])).toBeUndefined();
    expect(await decide([rule("ask", 1000)], [add("a.bin", fp)])).toBeUndefined();
    // Over the threshold it holds, as before.
    const big = await fingerprintOf(put("b.bin", 5000));
    expect(await decide([rule("deny", 1000)], [add("b.bin", big)])).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // The sizes of every add are summed.
    expect(await decide([rule("deny", 1000)], [add("a.bin", fp), add("b.bin", big)])).toMatchObject({ deny: { code: "RULE_DENIED" } });
    expect(await decide([rule("deny", 6000)], [add("a.bin", fp), add("b.bin", big)])).toBeUndefined();
  });

  test("the swap: a small file at decision time under a large content's fingerprint is asked (or denied), not let through", async () => {
    // The agent means to commit a 5000-byte file: the op carries its fingerprint.
    const large = await fingerprintOf(put("next.bin", 5000, 9));
    // While the rule looks, the path holds 100 bytes; the large file is swapped in before the commit lands.
    put("a.bin", 100);
    expect(await decide([rule("ask", 1000)], [add("a.bin", large)])).toMatchObject({ ask: { rule: "user.ask", command: "asset.add" } });
    expect(await decide([rule("deny", 1000)], [add("a.bin", large)])).toMatchObject({ deny: { code: "RULE_DENIED" } });
  });

  test("a file grown after the decision is not the content the record names", async () => {
    const path = put("a.bin", 100);
    const fp = await fingerprintOf(path);
    // Decided at 100 bytes: let through, and the commit records `fp`.
    expect(await decide([rule("ask", 1000)], [add("a.bin", fp)])).toBeUndefined();
    // The agent grows the file afterwards: the recorded fingerprint names 100 bytes, not these,
    // so every read of the asset checking it refuses the file, and the size is not known for it.
    put("a.bin", 5000);
    const fh = await open(path, "r");
    try {
      const { size, mtimeNs } = await fh.stat({ bigint: true });
      expect(await fingerprintMatches(fp, fh, size, mtimeNs)).toBe(false);
    } finally {
      await fh.close();
    }
    expect(await fingerprintedSize(path, fp)).toBeUndefined();
    // Decided now (a commit sent after the growth), the same op is asked for.
    expect(await decide([rule("ask", 1000)], [add("a.bin", fp)])).toMatchObject({ ask: {} });
  });

  test("a sampled (over 192 KiB) and a whole-file fingerprint measure the same way", async () => {
    const path = put("s.bin", 300 * 1024);
    expect(await fingerprintedSize(path, await fingerprintOf(path))).toBe(300 * 1024);
    expect(await fingerprintedSize(path, await fingerprintOf(path, "blake3"))).toBe(300 * 1024);
  });

  test("anything but the named content is a size not known, which holds (fails closed)", async () => {
    const path = put("a.bin", 100);
    for (const fp of [undefined, 42, "", "fp2:xyz", `fp9:${"0".repeat(64)}`, `fp2:${"0".repeat(64)}`]) {
      expect(await fingerprintedSize(path, fp)).toBeUndefined();
      expect(await decide([rule("ask", 1000)], [add("a.bin", fp)])).toMatchObject({ ask: {} });
    }
    // Gone, or a folder (measured alone and decided).
    const fp = await fingerprintOf(path);
    expect(await fingerprintedSize(join(dir, "media", "gone.bin"), fp)).toBeUndefined();
    expect(await fingerprintedSize(join(dir, "media"), fp)).toBeUndefined();
    expect(await decide([rule("ask", 1000)], [{ ...add("x", fp), location: { root: { kind: "project" }, path: "media" } }])).toMatchObject({ ask: {} });
    expect(await decide([rule("deny", 1000)], [add("gone.bin", fp)])).toMatchObject({ deny: { code: "RULE_DENIED" } });
  });

  test.skipIf(process.platform === "win32")("a link is followed: to the named content it measures normally", async () => {
    const fp = await fingerprintOf(put("a.bin", 100));
    symlinkSync(join(dir, "media", "a.bin"), join(dir, "media", "link.bin"));
    expect(await fingerprintedSize(join(dir, "media", "link.bin"), fp)).toBe(100);
    expect(await decide([rule("ask", 1000)], [add("link.bin", fp)])).toBeUndefined();
    expect(await decide([rule("ask", 50)], [add("link.bin", fp)])).toMatchObject({ ask: {} });
  });

  test.skipIf(process.platform === "win32")("a FIFO is never opened: the decision does not wait on it", async () => {
    const fifo = join(dir, "media", "pipe");
    execFileSync("mkfifo", [fifo]);
    expect(await fingerprintedSize(fifo, `fp2:${"0".repeat(64)}`)).toBeUndefined();
    expect(await decide([rule("ask", 1000)], [add("pipe", `fp2:${"0".repeat(64)}`)])).toMatchObject({ ask: {} });
    // Nor one a link leads to.
    symlinkSync(fifo, join(dir, "media", "to-pipe"));
    expect(await fingerprintedSize(join(dir, "media", "to-pipe"), `fp2:${"0".repeat(64)}`)).toBeUndefined();
    expect(await decide([rule("ask", 1000)], [add("to-pipe", `fp2:${"0".repeat(64)}`)])).toMatchObject({ ask: {} });
  });

  test("a relink (asset.update naming a file) is measured as an add; one naming no file adds nothing", async () => {
    const small = await fingerprintOf(put("a.bin", 100));
    const large = await fingerprintOf(put("b.bin", 5000));
    // Add small, pass; relink to the large file: asked, or denied.
    expect(await decide([rule("ask", 1000, "asset.*")], [add("a.bin", small)])).toBeUndefined();
    expect(await decide([rule("ask", 1000, "asset.*")], [relink("b.bin", large)])).toMatchObject({ ask: { rule: "user.ask", command: "asset.update" } });
    expect(await decide([rule("deny", 1000, "asset.*")], [relink("b.bin", large)])).toMatchObject({ deny: { code: "RULE_DENIED" } });
    // The swap through a relink: a small file under the large content's fingerprint holds too.
    expect(await decide([rule("ask", 1000, "asset.*")], [relink("a.bin", large)])).toMatchObject({ ask: {} });
    // A relink to a matching small file passes.
    expect(await decide([rule("ask", 1000, "asset.*")], [relink("a.bin", small)])).toBeUndefined();
    // An add and a relink in one transaction are summed.
    expect(await decide([rule("ask", 150, "asset.*")], [add("a.bin", small), relink("a.bin", small)])).toMatchObject({ ask: {} });
    expect(await decide([rule("ask", 250, "asset.*")], [add("a.bin", small), relink("a.bin", small)])).toBeUndefined();
    // An asset.update without a location names no file: 0 bytes, beside an add it is not counted.
    const { location: _, ...noFile } = relink("b.bin", large);
    expect(await decide([rule("deny", 0, "asset.*")], [noFile])).toBeUndefined();
    expect(await decide([rule("deny", 150, "asset.*")], [add("a.bin", small), noFile])).toBeUndefined();
  });
});
