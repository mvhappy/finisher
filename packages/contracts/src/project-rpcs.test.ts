import { Schema } from "effect";
import { expect, test } from "vitest";
import { FinRpcs, ProjectListSuccess, ProjectOpenPayload, ruleOf } from "./index.ts";

test("project_list_rpc: listed in FinRpcs, reads with project.read and no resolver", () => {
  expect(FinRpcs.requests.has("project.list")).toBe(true);
  expect(ruleOf("project.list")).toEqual({ scopes: ["project.read"] });
});

test("project_list_entry: the fields, with name and dir optional", () => {
  const decode = Schema.decodeUnknownSync(ProjectListSuccess);
  const full = { projectId: "01p", name: "Reel", open: true, available: true, lastOpenedAt: 5, dir: "/p" };
  expect(decode({ projects: [full, { projectId: "01q", open: false, available: false, lastOpenedAt: 1 }] }).projects).toHaveLength(2);
  expect(() => decode({ projects: [{ projectId: "01q", open: false, lastOpenedAt: 1 }] })).toThrow();
});

test("project_open_payload: by folder or by project id", () => {
  const decode = Schema.decodeUnknownSync(ProjectOpenPayload);
  expect(decode({ dir: "/p" }).dir).toBe("/p");
  expect(decode({ projectId: "01p" }).projectId).toBe("01p");
  // Which one is given is the chain's check (exactly one), not the schema's.
  expect(decode({})).toEqual({});
});
