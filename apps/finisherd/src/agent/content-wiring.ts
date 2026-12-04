// The agent content the runtime runs on (P0 Task 10; plugins-first-class §2.5, §3.2): roles, saved
// prompts and `fin guide` topics come from 8J's consumers over the enabled packs and nothing else.
// The app's own (seven roles, `make-shorts`, twenty topics) are the bundled pack `@finisher/agents`
// (`resources/plugins/bundled/agents`), installed and checked at start like every bundled plugin;
// the host keeps no role, prompt or topic file of its own. With the pack disabled nothing of it
// exists: `editor` is `NAME_UNQUALIFIED` whose fix names the pack, refused when a session starts,
// before any provider is spawned (the planner resolves the role first).
import type { ControlStore } from "../control/db.ts";
import type { AgentStore } from "./store.ts";
import type { PackContent } from "./definitions/pack-content.ts";
import { type KindGated, kindGated } from "./definitions/kind-gate.ts";
import { pluginPackContent } from "./definitions/plugin-pack-content.ts";
import { checkBundleNames } from "./definitions/prompts.ts";
import { RoleCatalogue } from "./definitions/roles.ts";
import { checkBundleTopics, guideTopics } from "./definitions/skills.ts";
import type { Viewer } from "./definitions/pack-content.ts";
import type { Topic } from "./guide.ts";
import type { Role } from "./roles.ts";

export interface AgentContentDeps {
  readonly control: ControlStore;
  readonly serverData: string;
  readonly store: Pick<AgentStore, "roleRecords">;
  readonly log: (message: string) => void;
  /** Tests: fixed roles reached by short name (`RoleCatalogue`'s `host`). */
  readonly roles?: ReadonlyMap<string, Role>;
  /** Tests (8J Task 10): the enabled packs' content, in place of the manifest-backed reader. */
  readonly packContent?: PackContent;
}

export interface AgentContent {
  /** Gated by `managed`'s forbidden kinds and plugins (8I Task 11c), the bundled `@finisher/agents` included. */
  readonly packContent: KindGated;
  readonly roleCatalogue: RoleCatalogue;
  /** The topics `viewer` may ask for, built at each use from the enabled packs. */
  readonly topics: (viewer?: Viewer) => ReadonlyMap<string, Topic>;
  /** The bundled packs that are off and would serve bare topic `slug` (`agent.guide`'s fix). */
  readonly topicHeldOff: (slug: string) => readonly string[];
  /**
   * Reads the installed packs once the plugins are settled (the bundled ones synced) and runs the
   * bundle's build checks (fc §4.4 step 5): two definitions a short name reaches, or a bundled
   * role naming a bare topic nothing bundled defines, stop the start.
   */
  readonly check: () => void;
}

export function agentContent(d: AgentContentDeps): AgentContent {
  const live = d.packContent === undefined ? pluginPackContent(d.control, d.serverData, d.log) : undefined;
  // Every consumer reads the gated content; the build checks read it ungated, so a forbidden kind
  // or plugin never stops the start (8I Task 11c, `kind-gate.ts`).
  const packContent = kindGated(d.packContent ?? live!);
  const roleCatalogue = new RoleCatalogue({ ...(d.roles === undefined ? {} : { host: d.roles }), packs: packContent, recordOf: (id) => d.store.roleRecords.of(id)?.id, snapshotOf: (id) => d.store.roleRecords.snapshotOf(id) });
  return {
    packContent,
    roleCatalogue,
    topics: (viewer) => guideTopics(packContent, viewer),
    topicHeldOff: (slug) => packContent.heldOff?.("skills", slug) ?? [],
    check: () => {
      live?.refresh();
      roleCatalogue.check();
      checkBundleNames(packContent.ungated);
      checkBundleTopics(packContent.ungated);
    },
  };
}
