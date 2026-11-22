// Security-fix exceptions to the dependency-age rule (AGENTS.md). A version that fixes a published
// advisory may be locked before it is old enough, if it is listed in `scripts/dep-age-allow.json`
// with the advisory it fixes. Only the age check is waived: a missing date, a yanked release or a
// hash mismatch still fails. Remove an entry once the version is old enough (the checks say when).
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

export const ALLOW_FILE = "scripts/dep-age-allow.json";
export const ECOSYSTEMS = ["cargo", "npm", "pypi"];
const ADVISORY = /^(GHSA(-[23456789cfghjmpqrvwx]{4}){3}|RUSTSEC-\d{4}-\d{4}|PYSEC-\d{4}-\d+|CVE-\d{4}-\d{4,}|GO-\d{4}-\d{4,})$/;

/** Name as each ecosystem's check keys it: PyPI names are PEP 503-normalised, the others as written. */
export const keyName = (ecosystem, name) => (ecosystem === "pypi" ? name.toLowerCase().replace(/[-_.]+/g, "-") : name);

/** Validated entries of the allow file's JSON `text`: `{ecosystem, name, version, advisory}`.
 * Throws on a malformed file or entry, so a typo can't silently waive nothing (or everything). */
export function parseAllow(text) {
  const doc = JSON.parse(text);
  if (!doc || !Array.isArray(doc.fixes)) throw new Error(`${ALLOW_FILE}: needs a "fixes" array`);
  return doc.fixes.map((e, i) => {
    const where = `${ALLOW_FILE} fixes[${i}]`;
    if (!e || typeof e !== "object") throw new Error(`${where}: not an object`);
    for (const k of ["ecosystem", "name", "version", "advisory"]) {
      if (typeof e[k] !== "string" || !e[k]) throw new Error(`${where}: "${k}" must be a non-empty string`);
    }
    if (!ECOSYSTEMS.includes(e.ecosystem)) throw new Error(`${where}: ecosystem must be one of ${ECOSYSTEMS.join(", ")}`);
    if (!ADVISORY.test(e.advisory)) throw new Error(`${where}: "${e.advisory}" is not a GHSA, RUSTSEC, PYSEC, CVE or GO advisory id`);
    return { ecosystem: e.ecosystem, name: e.name, version: e.version, advisory: e.advisory };
  });
}

/** Map "name@version" -> advisory for one ecosystem, from `root`'s allow file (empty without one). */
export function loadAllow(root, ecosystem) {
  const path = join(root, ALLOW_FILE);
  if (!existsSync(path)) return new Map();
  return new Map(
    parseAllow(readFileSync(path, "utf8"))
      .filter((e) => e.ecosystem === ecosystem)
      .map((e) => [`${keyName(ecosystem, e.name)}@${e.version}`, e.advisory]),
  );
}
