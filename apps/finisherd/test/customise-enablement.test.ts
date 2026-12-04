// Per-project enablement (8I Task 11a; plugins-first-class §4.6, §4.7): a plugin is offered in a
// project when every term admits it (the server's switch, `managed`, the switched-on profiles, a
// trusted project file's `disable` and the profile it names, the person's own switch). Each term
// only narrows what is offered: commands, content and analyzers; a call answers
// `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`. Hooks and pins are not touched here. Pure: no server, no
// native module (the wiring into the command registry, content and analyzers is
// `plugins-project-offer.test.ts`, which loads fin-node).

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { PluginCommandList, ProfileContribution } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { AnalyzerRow } from "../src/analysis/choose.ts";
import { plugins0014 } from "../src/control/migrations/plugins/0014.ts";
import { enablementOf, type EnablementInput, inputOf } from "../src/customise/enablement.ts";
import { Enablement, type EnablementDeps } from "../src/customise/offered.ts";
import { PROJECT_CUSTOMISE_FILE, ProjectFiles } from "../src/customise/project-file.ts";
import type { Snapshot, SnapshotPack } from "../src/customise/types.ts";
import { offeredAnalyzers, offeredCommands, offeredContent } from "../src/plugins/offer-filter.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";

const P = "01P00000000000000000000001";
const row = (id: string, more: Partial<{ enabled: boolean; state: string }> = {}) => ({ id, enabled: true, state: "active", ...more });
const profile = (name: string, plugins: ProfileContribution["plugins"]): ProfileContribution => ({ name, title: `msg.${name}`, values: {}, ...(plugins === undefined ? {} : { plugins }) }) as ProfileContribution;
const pack = (id: string, profiles: ProfileContribution[] = []): SnapshotPack => ({ id, home: "plugin", settings: [], profiles });
const base = (over: Partial<Snapshot> = {}): Snapshot => ({ kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over });

const finErr = (exit: Exit.Exit<unknown, FinError>): FinError => {
  if (Exit.isSuccess(exit)) throw new Error("expected a failure");
  const f = exit.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined;
  if (f === undefined) throw new Error(`no failure: ${String(exit.cause)}`);
  return f.error;
};

describe("the intersection", () => {
  test("intersection_each_term_narrows", () => {
    const input: EnablementInput = {
      rows: [row("@a/all"), row("@a/off", { enabled: false }), row("@a/revoked", { state: "revoked" }), row("@m/forbidden"), row("@b/profiled"), row("@c/filed"), row("@d/personal"), row("@d/crash", { state: "crashLoop" })],
      forbidden: ["@m/*"],
      profiles: [{ id: "@x/p:only", plugins: { except: ["@b/profiled"] } }],
      projectFile: { disable: ["@c/filed", "@nobody/here"] },
      person: [
        { pluginId: "@d/personal", enabled: false, by: "console:owner", at: 5 },
        { pluginId: "@a/all", enabled: true, by: "console:owner", at: 6 },
      ],
    };
    const got = enablementOf(input);
    const by = (id: string) => got.get(id)?.narrowedBy.map((n) => n.by);
    expect(got.get("@a/all")).toMatchObject({ offered: true, narrowedBy: [], person: { enabled: true, setBy: "console:owner", setAt: 6 } });
    expect(by("@a/off")).toEqual(["server"]);
    expect(by("@a/revoked")).toEqual(["server"]);
    expect(by("@m/forbidden")).toEqual(["managed"]);
    expect(got.get("@b/profiled")?.narrowedBy).toEqual([{ by: "profile", profileId: "@x/p:only" }]);
    expect(by("@c/filed")).toEqual(["projectFile"]);
    expect(by("@d/personal")).toEqual(["person"]);
    // A crash loop is not a term of enablement: the run answers it.
    expect(got.get("@d/crash")?.offered).toBe(true);
    // A plugin no row holds is not listed.
    expect(got.has("@nobody/here")).toBe(false);

    // Every term that narrows is listed, in the order checked.
    const all = enablementOf({
      rows: [row("@e/every", { enabled: false })],
      forbidden: ["@e/every"],
      profiles: [{ id: "@x/p:a", plugins: { only: ["@finisher/*"] } }, { id: "@x/p:b", plugins: { except: ["@e/*"] } }],
      projectFile: { disable: ["@e/every"], profile: { id: "@x/p:c", plugins: { except: ["@e/every"] } } },
      person: [{ pluginId: "@e/every", enabled: false, by: "console:owner", at: 1 }],
    });
    expect(all.get("@e/every")?.narrowedBy).toEqual([
      { by: "server" },
      { by: "managed" },
      { by: "profile", profileId: "@x/p:a" },
      { by: "profile", profileId: "@x/p:b" },
      { by: "projectFile" },
      { by: "projectFile", profileId: "@x/p:c" },
      { by: "person" },
    ]);
  });

  test("the snapshot's terms: current profiles only, the trusted file and its named profile", () => {
    const packs = [pack("@x/p", [profile("brand", { only: ["@finisher/*"] }), profile("stale", { except: ["@a/*"] }), profile("proj", { except: ["@b/b"] })])];
    const snapshot = base({
      packs,
      managed: { forbid: { plugins: ["@m/m"] } },
      activeProfiles: [
        { id: "@x/p:brand", layer: "user", sha256: "", current: true },
        { id: "@x/p:stale", layer: "user", sha256: "", current: false },
      ],
      project: { trusted: { plugins: { disable: ["@c/c"] }, profile: "@x/p:proj" } },
    });
    const input = inputOf(snapshot, [row("@finisher/core"), row("@a/a"), row("@b/b")], []);
    expect(input.forbidden).toEqual(["@m/m"]);
    expect(input.profiles).toEqual([{ id: "@x/p:brand", plugins: { only: ["@finisher/*"] } }]);
    expect(input.projectFile).toEqual({ disable: ["@c/c"], profile: { id: "@x/p:proj", plugins: { except: ["@b/b"] } } });
    // An untrusted file is no term at all.
    expect(inputOf(base({ project: { trusted: null } }), [], []).projectFile).toBeUndefined();
  });
});

describe("the offer filters", () => {
  const list: PluginCommandList = {
    digest: "full",
    commands: [
      { name: "plugin:@a/tools/cut", plugin: "@a/tools@1.0.0", command: "cut", title: "msg.cut", args: {}, writes: true, timeoutS: 10 },
      { name: "plugin:@c/filed/go", plugin: "@c/filed@2.0.0", command: "go", title: "msg.go", args: {}, writes: false, timeoutS: 10 },
    ],
  } as unknown as PluginCommandList;
  const offer = enablementOf({ rows: [row("@a/tools"), row("@c/filed"), row("@b/pack")], profiles: [{ id: "@x/p:q", plugins: { except: ["@b/pack"] } }], projectFile: { disable: ["@c/filed"] }, person: [] });

  test("project_file_disable_hides_commands_not_hooks", () => {
    const got = offeredCommands(list, (id) => offer.get(id)?.offered === true, (cmds) => `digest:${cmds.map((c) => c.name).join(",")}`);
    expect(got.commands.map((c) => c.name)).toEqual(["plugin:@a/tools/cut"]);
    // The digest is the filtered list's, so `fin` caches each project's list apart.
    expect(got.digest).toBe("digest:plugin:@a/tools/cut");
    // The project file names a term that never stops a hook: only a person's own switch can (Task 11b).
    expect(offer.get("@c/filed")?.narrowedBy).toEqual([{ by: "projectFile" }]);
  });

  test("profile_except_hides_content_not_hooks", async () => {
    let served = 0;
    const get = offeredContent(
      (req: { readonly id: string; readonly projectId?: string }) => Effect.sync(() => ((served += 1), { id: req.id })),
      (projectId, pluginId) => {
        // Without a project, the server's offer: only `managed` narrows, and it forbids nothing here.
        const o = projectId === undefined ? undefined : offer.get(pluginId);
        return o === undefined || o.offered ? Effect.void : Effect.fail({ code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", details: { plugin: pluginId, projectId, by: o.narrowedBy[0]!.by } } as unknown as FinError);
      },
    );
    const refused = finErr(await Effect.runPromiseExit(get({ id: "@b/pack", projectId: P })));
    expect(refused.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(refused.details).toEqual({ plugin: "@b/pack", projectId: P, by: "profile" });
    expect(served).toBe(0);
    // Without a project the server's offer applies (asked too, Task 11b).
    await Effect.runPromise(get({ id: "@b/pack" }));
    expect(served).toBe(1);
  });

  test("analyzers_for_project_narrowed", () => {
    const a = (plugin: string, id: string) => ({ id: `${plugin}:${id}`, plugin: { id: plugin, version: "1.0.0", source: "registry", bundled: false } }) as unknown as AnalyzerRow;
    const rows = [a("@a/tools", "words"), a("@c/filed", "scenes"), a("@b/pack", "faces")];
    expect(offeredAnalyzers(rows, (id) => offer.get(id)?.offered === true).map((r) => r.id)).toEqual(["@a/tools:words"]);
  });
});

describe("the service", () => {
  let tmp: string;
  let dir: string;
  let db: DatabaseSync;
  let trust: Map<string, string>;
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "fin-enable-"));
    dir = join(tmp, "P");
    mkdirSync(dir);
    trust = new Map();
    db = new DatabaseSync(":memory:");
    plugins0014.up(db);
  });
  afterEach(() => {
    db.close();
    rmSync(tmp, { recursive: true, force: true });
  });

  const files = () => new ProjectFiles({ dirOf: (id) => (id === P ? dir : undefined), trustOf: (id) => (trust.has(id) ? { customiseHash: trust.get(id)! } : undefined) });
  const service = (rows = [row("@a/tools"), row("@c/filed")], more: Partial<EnablementDeps> = {}) => {
    const people = new PluginProjects({ db }, () => 42);
    const enablement = new Enablement({
      sources: { build: async (projectId, at = {}) => ({ snapshot: base(projectId === undefined ? {} : { project: { trusted: at.dir === undefined ? null : files().layer(projectId, at.dir).trusted([]) } }), problems: [] }) },
      rows: () => rows,
      people,
      ...more,
    });
    return { people, enablement };
  };
  const trustDisabling = (folder: string) => {
    writeFileSync(join(folder, PROJECT_CUSTOMISE_FILE), JSON.stringify({ plugins: { disable: ["@c/filed"] } }));
    trust.set(P, files().state(P, [], folder).customiseHash!);
  };

  test("not_enabled_call_answers_code", async () => {
    const { people, enablement } = service();
    await Effect.runPromise(enablement.check(P, "@a/tools", { captured: dir }));
    people.set(P, "@a/tools", false, "console:owner");
    const e = finErr(await Effect.runPromiseExit(enablement.check(P, "@a/tools", { captured: dir })));
    expect(e.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(e.details).toEqual({ plugin: "@a/tools", projectId: P, by: "person" });
    expect(e.fix).toContain("plugin project");
    // Another project is not narrowed by it.
    await Effect.runPromise(enablement.check("01P00000000000000000000002", "@a/tools", "open"));
  });

  test("the server's own switch is answered by each surface, not as the project's", async () => {
    const { people, enablement } = service([row("@a/off", { enabled: false })]);
    people.set(P, "@a/off", false, "console:owner");
    await Effect.runPromise(enablement.check(P, "@a/off", { captured: dir }));
    expect((await enablement.forProject(P, { captured: dir })).get("@a/off")?.narrowedBy.map((n) => n.by)).toEqual(["server", "person"]);
  });

  test("a trusted project file narrows; an untrusted or changed one does not", async () => {
    const { enablement } = service();
    writeFileSync(join(dir, PROJECT_CUSTOMISE_FILE), JSON.stringify({ plugins: { disable: ["@c/filed"] } }));
    expect((await enablement.forProject(P, { captured: dir })).get("@c/filed")?.offered).toBe(true);
    trust.set(P, files().state(P, []).customiseHash!);
    expect((await enablement.forProject(P, { captured: dir })).get("@c/filed")?.narrowedBy).toEqual([{ by: "projectFile" }]);
    writeFileSync(join(dir, PROJECT_CUSTOMISE_FILE), JSON.stringify({ plugins: { disable: [] } }));
    expect((await enablement.forProject(P, { captured: dir })).get("@c/filed")?.offered).toBe(true);
  });

  test("a captured folder is the one read, not the open one", async () => {
    // The open project's folder is another one (a reopened or moved project) with no file there.
    const open = join(tmp, "open");
    mkdirSync(open);
    const { enablement } = service(undefined, { dirOf: (id) => (id === P ? open : undefined) });
    trustDisabling(dir);
    expect((await enablement.forProject(P, { captured: dir })).get("@c/filed")?.narrowedBy).toEqual([{ by: "projectFile" }]);
    expect((await enablement.forProject(P, "open")).get("@c/filed")?.offered).toBe(true);
  });

  test("none captured, none read: the open folder is not a fallback", async () => {
    const { enablement } = service(undefined, { dirOf: (id) => (id === P ? dir : undefined) });
    trustDisabling(dir);
    expect((await enablement.forProject(P, "open")).get("@c/filed")?.narrowedBy).toEqual([{ by: "projectFile" }]);
    expect((await enablement.forProject(P, { captured: undefined })).get("@c/filed")?.offered).toBe(true);
    await Effect.runPromise(enablement.check(P, "@c/filed", { captured: undefined }));
  });

  test("a failing stale update is logged, never the read's", async () => {
    const logged: string[] = [];
    const { enablement } = service(undefined, {
      stale: () => {
        throw new Error("review store is locked");
      },
      log: (m) => void logged.push(m),
    });
    trustDisabling(dir);
    expect((await enablement.forProject(P, { captured: dir })).get("@c/filed")?.offered).toBe(false);
    expect(logged).toEqual([expect.stringContaining("review store is locked")]);
  });
});
