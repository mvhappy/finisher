// `managed`'s `forbid.kinds` (8I Task 11c; plugins-first-class §4.2): a forbidden contribution kind
// is served from no pack, bundled and `@local` included, with or without a project; the plugin's
// other kinds are still offered; `plugin.project.list` reports `narrowedBy: managed` with the
// kind; forbidding `hooks` stops every plugin's handlers as a forbidden plugin's stop. Pure: the
// intersection, the offer, the surfaces' filters, the hook stops and the agent content's gate.

import { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { PluginCommandList, RoleDefinition, SavedPrompt, Skill } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { kindGated } from "../src/agent/definitions/kind-gate.ts";
import { agentContent } from "../src/agent/content-wiring.ts";
import type { PackContent, PackDefinition } from "../src/agent/definitions/pack-content.ts";
import { plugins0014 } from "../src/control/migrations/plugins/0014.ts";
import { enablementOf, inputOf, kindForbidden, managedForbids } from "../src/customise/enablement.ts";
import { hookStops } from "../src/customise/hook-stops.ts";
import { Enablement } from "../src/customise/offered.ts";
import { servedFacts } from "../src/customise/sources.ts";
import type { ManagedDoc, Snapshot, SnapshotPack } from "../src/customise/types.ts";
import { offeredCommands, offeredContent } from "../src/plugins/offer-filter.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";

const P = "01P00000000000000000000001";
const TOOLS = "@a/tools";
const LOOKS = "@b/looks";
const LOCAL = "@local/user";

const pack = (id: string, kinds: string[], over: Partial<SnapshotPack> = {}): SnapshotPack => ({ id, home: "plugin", settings: [], profiles: [], definitions: {}, titles: {}, kinds, ...over });
const snapshotOf = (managed: ManagedDoc, packs: SnapshotPack[] = [pack(TOOLS, ["commands", "hooks", "captionStyles"]), pack(LOOKS, ["captionStyles"])]): Snapshot => ({
  kernel: KERNEL_KEYS,
  packs,
  server: {},
  user: {},
  managed,
  activeProfiles: [],
});
const ROWS = [
  { id: TOOLS, enabled: true, state: "active" },
  { id: LOOKS, enabled: true, state: "active" },
];
const FORBID = { forbid: { kinds: ["captionStyles", "commands"] } };

let db: DatabaseSync;
beforeEach(() => {
  db = new DatabaseSync(":memory:");
  plugins0014.up(db);
});
afterEach(() => db.close());

const enablement = (managed: ManagedDoc, built: Array<string | undefined> = []) =>
  new Enablement({
    sources: {
      build: async (projectId) => {
        built.push(projectId);
        return { snapshot: snapshotOf(managed), problems: [] };
      },
    },
    rows: () => ROWS,
    people: new PluginProjects({ db }),
  });
const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error("expected a failure");
  return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
};

describe("kindForbidden", () => {
  test("names the kinds managed forbids, nothing from an unreadable file", () => {
    expect(kindForbidden(snapshotOf(FORBID), "commands")).toBe(true);
    expect(kindForbidden(snapshotOf(FORBID), "hooks")).toBe(false);
    expect(kindForbidden(snapshotOf({}), "commands")).toBe(false);
    expect(kindForbidden(snapshotOf({ forbid: { kinds: ["commands"] }, unreadable: true }), "commands")).toBe(false);
  });
});

describe("the offer", () => {
  test("unforbidden_kinds_of_same_plugin_still_offered", async () => {
    const o = await enablement(FORBID).forProject(P, { captured: undefined });
    // The plugin stays offered: only its forbidden kinds are listed, each with the kind.
    expect(o.get(TOOLS)).toMatchObject({
      offered: true,
      narrowedBy: [
        { by: "managed", kind: "commands" },
        { by: "managed", kind: "captionStyles" },
      ],
    });
    expect(o.get(LOOKS)).toMatchObject({ offered: true, narrowedBy: [{ by: "managed", kind: "captionStyles" }] });
    expect(o.offeredKind(TOOLS, "hooks")).toBe(true);
    expect(o.offeredKind(TOOLS, "commands")).toBe(false);
    // A pack no row holds (a person's own) is held to the kind too.
    expect(o.offeredKind(LOCAL, "captionStyles")).toBe(false);
    expect(o.offeredKind(LOCAL, "formatTemplates")).toBe(true);
  });

  test("a kind term is listed after the plugin's own terms, which still decide offered", () => {
    const by = enablementOf({ ...inputOf(snapshotOf({ forbid: { plugins: [TOOLS], kinds: ["hooks"] } }), ROWS, []) });
    expect(by.get(TOOLS)).toMatchObject({
      offered: false,
      narrowedBy: [{ by: "managed" }, { by: "managed", kind: "hooks" }],
    });
  });

  test("managed_forbids_kind_everywhere: a call answers the code with the kind", async () => {
    const e = enablement(FORBID);
    const inP = await failure(e.check(P, TOOLS, { captured: undefined }, "commands"));
    expect([inP.code, inP.details]).toEqual(["PLUGIN_NOT_ENABLED_FOR_PROJECT", { plugin: TOOLS, projectId: P, by: "managed", kind: "commands" }]);
    const local = await failure(e.check(P, LOCAL, { captured: undefined }, "captionStyles"));
    expect(local.details).toEqual({ plugin: LOCAL, projectId: P, by: "managed", kind: "captionStyles" });
    await Effect.runPromise(e.check(P, TOOLS, { captured: undefined }, "hooks"));
    await Effect.runPromise(e.check(P, TOOLS, { captured: undefined }));
  });

  test("forbidden_kind_hidden_without_project", async () => {
    const built: Array<string | undefined> = [];
    const e = enablement(FORBID, built);
    const o = await e.forProject(undefined, { captured: undefined });
    expect(built).toEqual([undefined]);
    expect(o.offeredKind(LOOKS, "captionStyles")).toBe(false);
    const why = await failure(e.check(undefined, LOOKS, { captured: undefined }, "captionStyles"));
    expect(why.details).toEqual({ plugin: LOOKS, by: "managed", kind: "captionStyles" });
  });
});

describe("the surfaces", () => {
  test("managed_forbids_kind_everywhere: commands, content and short names", async () => {
    const o = await enablement(FORBID).forProject(P, { captured: undefined });
    const info = (plugin: string) => ({ name: `plugin:${plugin}/go`, plugin: `${plugin}@1.0.0`, command: "go", title: "t", args: {}, writes: false, timeoutS: 10 });
    const list = { digest: "d", commands: [info(TOOLS)] } as unknown as PluginCommandList;
    expect(offeredCommands(list, (id) => o.offeredKind(id, "commands"), () => "d2").commands).toEqual([]);
    // A content read passes its kind to the check: a style is refused, a template is served.
    const kinds: Array<string | undefined> = [];
    const get = offeredContent(
      (req: { readonly id: string; readonly kind: string; readonly projectId?: string }) => Effect.succeed(req.id),
      (_projectId, _id, kind) => Effect.sync(() => void kinds.push(kind)),
    );
    await Effect.runPromise(get({ id: LOCAL, kind: "captionStyle" }));
    await Effect.runPromise(get({ id: LOCAL, kind: "formatTemplate", projectId: P }));
    expect(kinds).toEqual(["captionStyles", "formatTemplates"]);
    // A forbidden kind's definitions reach no short name (`customise.names`, the name resolver).
    const facts = pack(LOOKS, ["captionStyles", "formatTemplates"], { definitions: { captionStyle: ["bold"], formatTemplate: ["web"] }, titles: { captionStyle: { bold: "Bold" } } });
    const served = servedFacts(facts, snapshotOf(FORBID).managed);
    expect(served.definitions).toEqual({ formatTemplate: ["web"] });
    expect(served.titles).toEqual({});
    expect(servedFacts(facts, {})).toBe(facts);
  });

  test("forbidden_hooks_kind_stops_handlers: every plugin's, for every event, a readable file only", () => {
    const stop = hookStops({ managed: () => ({ forbid: { kinds: ["hooks"] } }), person: () => undefined });
    expect(stop(TOOLS, P)).toContain("hooks");
    expect(stop(LOOKS, undefined)).toContain("hooks");
    expect(hookStops({ managed: () => ({ forbid: { kinds: ["hooks"] }, unreadable: true }), person: () => undefined })(TOOLS, P)).toBeUndefined();
    expect(hookStops({ managed: () => FORBID, person: () => undefined })(TOOLS, P)).toBeUndefined();
  });

  test("managed_forbidden_plugin_serves_no_agent_content (8I review B3): by its pack, no kind forbidden", () => {
    const def = <T>(pack: string, local: string): PackDefinition<T> => ({ id: `${pack}:${local}`, pack, local, source: "bundled", shortName: true, sha256: "", definition: {} as T });
    const raw: PackContent = { roles: () => [def<RoleDefinition>(TOOLS, "editor"), def<RoleDefinition>(LOOKS, "critic")], prompts: () => [def<SavedPrompt>(TOOLS, "tidy")], skills: () => [def<Skill>(LOOKS, "cuts")] };
    const gated = kindGated(raw);
    const managed: ManagedDoc = { forbid: { plugins: [TOOLS] } };
    gated.useForbidden((kind, pack) => managedForbids(managed, kind, pack));
    expect(gated.roles().map((d) => d.id)).toEqual([`${LOOKS}:critic`]);
    expect(gated.prompts()).toEqual([]);
    expect(gated.skills()).toHaveLength(1);
    expect(gated.ungated.roles()).toHaveLength(2);
  });

  test("managed_forbids_roles_hides_the_bundled_agents_pack: through the agent content the runtime reads (P0 Task 10)", () => {
    const AGENTS = "@finisher/agents";
    const def = <T>(pack: string, local: string): PackDefinition<T> => ({ id: `${pack}:${local}`, pack, local, source: "bundled", shortName: true, sha256: "", definition: { name: local, rules: [] } as T });
    const raw: PackContent = { roles: () => [def<RoleDefinition>(AGENTS, "editor")], prompts: () => [def<SavedPrompt>(AGENTS, "make-shorts")], skills: () => [def<Skill>(AGENTS, "cuts")] };
    const content = agentContent({ control: {} as never, serverData: "/nowhere", store: { roleRecords: { of: () => undefined } } as never, log: () => {}, packContent: raw });
    expect(content.packContent.roles().map((d) => d.id)).toEqual([`${AGENTS}:editor`]);
    // `customise/wiring.ts` installs the gate; `managed` forbids the roles kind: no pack serves a role, the bundled one included.
    let managed: ManagedDoc = { forbid: { kinds: ["roles"] } };
    content.packContent.useForbidden((kind, pack) => managedForbids(managed, kind, pack));
    expect(content.packContent.roles()).toEqual([]);
    expect(content.roleCatalogue.all()).toEqual([]);
    expect(content.packContent.prompts()).toHaveLength(1);
    // The build checks read it ungated.
    expect(content.packContent.ungated.roles()).toHaveLength(1);
    // Forbidding the pack itself hides every kind of it.
    managed = { forbid: { plugins: [AGENTS] } };
    expect([content.packContent.roles(), content.packContent.prompts(), content.packContent.skills()]).toEqual([[], [], []]);
  });

  test("managedForbids: the kind, or the plugin (a `/*` entry too); an unreadable file neither", () => {
    expect(managedForbids({ forbid: { plugins: ["@a/*"] } }, "fontCatalogs", TOOLS)).toBe(true);
    expect(managedForbids({ forbid: { plugins: [TOOLS] } }, "fontCatalogs", LOOKS)).toBe(false);
    expect(managedForbids({ forbid: { kinds: ["fontCatalogs"] } }, "fontCatalogs", LOOKS)).toBe(true);
    expect(managedForbids({ forbid: { plugins: [TOOLS], kinds: ["fontCatalogs"] }, unreadable: true }, "fontCatalogs", TOOLS)).toBe(false);
  });

  test("managed_forbids_kind_everywhere: agent content, its build checks unfiltered", () => {
    const def = <T>(local: string): PackDefinition<T> => ({ id: `${TOOLS}:${local}`, pack: TOOLS, local, source: "bundled", shortName: true, sha256: "", definition: {} as T });
    const raw: PackContent = { roles: () => [def<RoleDefinition>("editor")], prompts: () => [def<SavedPrompt>("tidy")], skills: () => [def<Skill>("cuts")] };
    const gated = kindGated(raw);
    expect(gated.roles()).toHaveLength(1);
    gated.useForbidden((kind) => kind === "roles" || kind === "skills");
    expect(gated.roles()).toEqual([]);
    expect(gated.skills()).toEqual([]);
    expect(gated.prompts()).toHaveLength(1);
    expect(gated.ungated.roles()).toHaveLength(1);
    // A gate that cannot be read serves as without one (an unreadable `managed` forbids no kind).
    gated.useForbidden(() => {
      throw new Error("managed unreadable");
    });
    expect(gated.roles()).toHaveLength(1);
  });
});
