// The library stage name of an analyzer (plan 8C Task 18, `stage.ts`), apart from `stage.ts` so
// that the chain's stage gate (`stage-gate.ts`, 8J Task 4 review) reads no library or catalogue
// module.
import { blake3Hex } from "@finisher/fin-node";
import { STAGE_NAME } from "../library/stage-name.ts";

export const STAGE_PREFIX = "analyze:";

/** The stage name of `plugin`'s `analyzer` (`stage.ts` module docs). */
export function stageNameOf(plugin: string, analyzer: string): string {
  const plain = `${STAGE_PREFIX}${plugin.replace(/^@/, "").replace("/", ".")}:${analyzer}`;
  return STAGE_NAME.test(plain) ? plain : `${STAGE_PREFIX}${blake3Hex(Buffer.from(`${plugin}:${analyzer}`)).slice(0, 16)}`;
}
