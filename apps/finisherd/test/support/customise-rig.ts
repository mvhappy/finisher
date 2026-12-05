// The customise handlers over real layer files (sub-project 9 Task 46): a server-data folder, two
// indexed projects, the real layer sources and the real layer writer, with the path worker's own
// read and write called in this thread. No pack is installed. A test file that uses it mocks
// `@finisher/fin-node` first (`settings-write.ts` reaches the native module through `config.ts`).
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Principal } from "@finisher/contracts";
import { hostEnv } from "../../src/agent/cli-kernel.ts";
import { readFileAsk, writeFileAsk } from "../../src/agent/path-files.ts";
import type { AuditInput } from "../../src/control/audit.ts";
import { customise0001 } from "../../src/control/migrations/customise/0001.ts";
import { customiseHandlers } from "../../src/customise/handlers.ts";
import { LocalPacks } from "../../src/customise/local-packs.ts";
import { layerFiles } from "../../src/customise/paths.ts";
import { ProjectFiles } from "../../src/customise/project-file.ts";
import { LayerSources } from "../../src/customise/sources.ts";
import { CustomiseStore } from "../../src/customise/store.ts";
import { LayerWriter, type PatchSection } from "../../src/customise/write.ts";
import { patchSection } from "../../src/settings-write.ts";

/** The two projects the rig indexes. */
export const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
export const Q = "01bbbbbbbbbbbbbbbbbbbbbbbb";

export type CustomiseRig = ReturnType<typeof customiseRig>;

export function customiseRig() {
  const sd = mkdtempSync(join(tmpdir(), "fin-customise-rig-"));
  const projects = mkdtempSync(join(tmpdir(), "fin-customise-rig-projects-"));
  // Each project's folder names it (`finisher.project.json`), as a project's folder does.
  for (const id of [P, Q]) {
    mkdirSync(join(projects, id), { recursive: true });
    writeFileSync(join(projects, id, "finisher.project.json"), JSON.stringify({ id, name: id }));
  }
  const db = new DatabaseSync(":memory:");
  customise0001.up(db);
  const trust = new Map<string, { customiseHash?: string }>();
  const store = new CustomiseStore({ db, tx: (f) => f() }, () => 1000);
  const dirOf = (id: string) => (id === P || id === Q ? join(projects, id) : undefined);
  const projectFiles = new ProjectFiles({ dirOf, trustOf: (id) => trust.get(id) });
  const sources = new LayerSources({
    files: layerFiles(sd, { settings: join(sd, "settings.json"), managed: join(sd, "managed-settings.json") }),
    store,
    packs: new LocalPacks({ serverData: sd, validate: async () => ({ ok: false, errors: [] }), canonical: { style: (b) => b, template: (b) => b as never } }),
    rows: () => [],
    factsOfRow: async () => ({ settings: [], profiles: [], definitions: {}, titles: {} }),
    project: (id, dir) => projectFiles.layer(id, dir),
  });
  const env = hostEnv();
  // The settings file's writer: the real one, until a test stands another in its place (`failSettingsWith`).
  let patch: PatchSection = patchSection;
  const writer = new LayerWriter({
    serverData: sd,
    store,
    patchSection: (...args) => patch(...args),
    trust: {
      trustOf: (id) => trust.get(id),
      // A compare-and-set, as `RuleStore.moveCustomiseTrust` is.
      moveCustomiseTrust: (id, from, to) => {
        if (trust.get(id)?.customiseHash !== from) return false;
        trust.set(id, { ...trust.get(id), customiseHash: to });
        return true;
      },
    },
    files: { read: async (path, max) => readFileAsk({ path, regular: true, max }, env, 0), write: async (w) => writeFileAsk(w, env) },
  });
  const audited: AuditInput[] = [];
  const logged: string[] = [];
  /** The handlers with no chain in front: the caller says who it is and whether a person is present. */
  const direct = customiseHandlers({
    guard: (_tag, self) => self,
    sources,
    writer,
    principalOf: (o) => (o as { principal: Principal }).principal,
    presentOf: (o) => (o as { present?: boolean }).present === true,
    authorizedDir: (_o, id) => dirOf(id),
    audit: { append: (r) => void audited.push(r) },
    log: (m) => void logged.push(m),
  });
  return {
    /** The server-data folder. */
    sd,
    /** The folder that holds both projects' folders. */
    projects,
    sources,
    writer,
    direct,
    /** What the direct handlers audited. */
    audited,
    /** The server's log, as the handlers wrote to it (the direct ones, and a chain's that is given `logged`). */
    logged,
    /** From now on the settings file's writer refuses every write of the `user` layer with `e`: a refusal the real one does not make today. */
    failSettingsWith(e: unknown) {
      patch = () => {
        throw e;
      };
    },
    dispose() {
      db.close();
      rmSync(sd, { recursive: true, force: true });
      rmSync(projects, { recursive: true, force: true });
    },
  };
}
