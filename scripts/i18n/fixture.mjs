// The smallest tree check-i18n.mjs reads, for its tests: a source catalogue, the contracts' error
// list, and one client file that names every key, so a row sees only the rule it is about.
import { fixtureRoot } from "../gate-helpers.mjs";

const entry = (message, description = "For translators.") => ({ message, description });

/** The fixture's source messages. */
export const MESSAGES = {
  "export.title": entry("Export"),
  "clips.count": entry("{count, plural, one {# clip} other {# clips}}"),
  "clips.moved": entry("{who} moved {count, number} to {track}"),
};

const json = (value) => `${JSON.stringify(value, null, 2)}\n`;
const errors = (codes) => json({ version: 1, codes: codes.map((code) => ({ code, class: "conflict", feature: "core" })) });

/**
 * A fixture root: `files` over the defaults. `messages` is the source catalogue's one area,
 * `codes` the error list, `ledger` the ledger's codes (null: no ledger file), `uses` the keys the
 * client names (default: all of `messages`).
 */
export function tree(files = {}, { messages = MESSAGES, codes = [], ledger = null, uses = Object.keys(messages) } = {}) {
  return fixtureRoot({
    "packages/i18n/messages/en/core.json": json(messages),
    "packages/contracts/errors.json": errors(codes),
    ...(ledger === null ? {} : { "scripts/i18n-error-ledger.json": json({ codes: ledger }) }),
    ...(uses.length === 0 ? {} : { "apps/client/src/uses.ts": `export const USES = ${JSON.stringify(uses)};\n` }),
    ...files,
  });
}

export { entry, json };
