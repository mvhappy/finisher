// `managed`'s `forbid.kinds` over the agents' pack content (8I Task 11c; plugins-first-class §4.2):
// a forbidden `roles`, `prompts` or `skills` kind is served from no pack. The consumers read the
// gated content; the start's build checks (`checkBundleNames`, `checkBundleTopics`) read `ungated`,
// so forbidding a kind never stops the server. The gate is installed late (`customise/wiring.ts`,
// once the layer sources exist); one that cannot be read serves as without one (an unreadable
// `managed` forbids no kind).
import type { PackContent } from "./pack-content.ts";

export interface KindGated extends PackContent {
  /** The content as read, for the build checks. */
  readonly ungated: PackContent;
  /** Serves no definition of a kind `forbidden` names, from now on. */
  useForbidden(forbidden: (kind: string) => boolean): void;
}

export function kindGated(content: PackContent): KindGated {
  let forbidden: ((kind: string) => boolean) | undefined;
  const served = (kind: string): boolean => {
    try {
      return forbidden?.(kind) !== true;
    } catch {
      return true;
    }
  };
  return {
    ungated: content,
    useForbidden: (f) => {
      forbidden = f;
    },
    roles: () => (served("roles") ? content.roles() : []),
    prompts: () => (served("prompts") ? content.prompts() : []),
    skills: () => (served("skills") ? content.skills() : []),
  };
}
