// `managed`'s `forbid.kinds` and `forbid.plugins` over the agents' pack content (8I Task 11c;
// plugins-first-class §4.2): a forbidden `roles`, `prompts` or `skills` kind is served from no
// pack, and a forbidden plugin's definitions of any kind from nowhere. The consumers read the
// gated content; the start's build checks (`checkBundleNames`, `checkBundleTopics`) read `ungated`,
// so forbidding a kind never stops the server. The gate is installed late (`customise/wiring.ts`,
// once the layer sources exist); one that cannot be read serves as without one (an unreadable
// `managed` forbids no kind).
import type { PackContent } from "./pack-content.ts";

export interface KindGated extends PackContent {
  /** The content as read, for the build checks. */
  readonly ungated: PackContent;
  /** Serves no definition `forbidden` names by its kind or its pack, from now on. */
  useForbidden(forbidden: (kind: string, pack: string) => boolean): void;
}

export function kindGated(content: PackContent): KindGated {
  let forbidden: ((kind: string, pack: string) => boolean) | undefined;
  const served = (kind: string, pack: string): boolean => {
    try {
      return forbidden?.(kind, pack) !== true;
    } catch {
      return true;
    }
  };
  const gate = <T extends { readonly pack: string }>(kind: string, all: ReadonlyArray<T>): T[] => all.filter((d) => served(kind, d.pack));
  return {
    ungated: content,
    useForbidden: (f) => {
      forbidden = f;
    },
    roles: () => gate("roles", content.roles()),
    prompts: () => gate("prompts", content.prompts()),
    skills: () => gate("skills", content.skills()),
    // The packs that are off: an error's fix names them, whatever `managed` forbids.
    ...(content.heldOff === undefined ? {} : { heldOff: (kind, local) => content.heldOff!(kind, local) }),
  };
}
