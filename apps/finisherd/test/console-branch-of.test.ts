// The console's `project takeover --branch` reference (U2 stage 3 Task 12) resolves as the store's
// `BranchIndex::resolve`/`ambiguity` do (fin-core `branch/mod.rs`): an id, `<name>#<id>`, or the
// name one branch not archived holds, ASCII case folded only.
import { expect, test } from "vitest";
import { branchOf } from "../src/console/commands/project.ts";

const b = (id: string, name: string, state = "active") => ({ id, name, display: name, state });
const code = (f: () => unknown) => {
  try {
    f();
    return undefined;
  } catch (e) {
    return (e as { code?: string }).code ?? (e as { error?: { code?: string } }).error?.code ?? String(e);
  }
};

test("an id, <name>#<id> and a name resolve; an archived name does not", () => {
  const listed = [b("main", "main"), b("br1", "side"), b("br2", "old", "archived")];
  expect(branchOf(listed, "br1")).toEqual({ id: "br1", name: "side" });
  expect(branchOf(listed, "SIDE")).toEqual({ id: "br1", name: "side" });
  expect(branchOf(listed, "old#br2")).toEqual({ id: "br2", name: "old" });
  expect(branchOf(listed, "br2")).toEqual({ id: "br2", name: "old" });
  expect(code(() => branchOf(listed, "old"))).toBe("BRANCH_NOT_FOUND");
  // `<name>#<id>` that names no branch is not read as a name.
  expect(code(() => branchOf([...listed, b("br3", "x#br9")], "x#br9"))).toBe("BRANCH_NOT_FOUND");
});

test("a name an active and a merged branch both hold is BRANCH_AMBIGUOUS, as in the store", () => {
  const listed = [b("main", "main"), b("br1", "x"), b("br2", "x", "merged")];
  expect(code(() => branchOf(listed, "x"))).toBe("BRANCH_AMBIGUOUS");
  expect(branchOf(listed, "x#br2")).toEqual({ id: "br2", name: "x" });
  // A merged branch alone holds its name.
  expect(branchOf([b("main", "main"), b("br4", "done", "merged")], "done")).toEqual({ id: "br4", name: "done" });
});

test("only ASCII letters fold, as the store's eq_ignore_ascii_case does", () => {
  const listed = [b("main", "main"), b("br1", "ä"), b("br2", "k")];
  expect(code(() => branchOf(listed, "Ä"))).toBe("BRANCH_NOT_FOUND");
  expect(code(() => branchOf(listed, "K"))).toBe("BRANCH_NOT_FOUND");
  expect(branchOf(listed, "K")).toEqual({ id: "br2", name: "k" });
});
