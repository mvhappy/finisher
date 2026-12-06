// The import graph of a set of entry files, as the page would load it: the repository files
// reached through imports that survive compilation, and the modules named outside the repository.
// An `import type` or `export type` statement is not followed: under `verbatimModuleSyntax`
// (tsconfig.base.json) TypeScript removes it whole and keeps every other import as written, so
// `import { type X } from "x"` still loads `x` and is followed.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, posix } from "node:path";
import { importsOf } from "./imports.mjs";
import { parseSource, SOURCE } from "../i18n/source.mjs";

/** The workspace's packages by name: `{ dir, exports }`. */
function workspacePackages(root) {
  const found = new Map();
  for (const group of ["packages", "apps"]) {
    if (!existsSync(join(root, group))) continue;
    for (const entry of readdirSync(join(root, group), { withFileTypes: true })) {
      const manifest = join(root, group, entry.name, "package.json");
      if (!entry.isDirectory() || !existsSync(manifest)) continue;
      const { name, exports } = JSON.parse(readFileSync(manifest, "utf8"));
      if (typeof name === "string") found.set(name, { dir: `${group}/${entry.name}`, exports: exports ?? {} });
    }
  }
  return found;
}

/** The workspace package `source` names and the export key it asks for, if any. */
function packageOf(packages, source) {
  const name = source.startsWith("@") ? source.split("/").slice(0, 2).join("/") : source.split("/")[0];
  const pkg = packages.get(name);
  return pkg === undefined ? undefined : { ...pkg, key: `.${source.slice(name.length)}` };
}

/** The exports of `manifest` (a package.json's path under `root`) whose key is `prefix` or under it, as files of the repository. */
export function exportedFiles(root, manifest, prefix) {
  const { exports } = JSON.parse(readFileSync(join(root, manifest), "utf8"));
  return Object.entries(exports ?? {})
    .filter(([key]) => key === prefix || key.startsWith(`${prefix}/`))
    .map(([, target]) => posix.join(posix.dirname(manifest), target));
}

/**
 * What `entries` (files of the repository) load: `files`, every repository file reached, sorted;
 * `external`, each module named outside the repository as `{ source, from, line }`; `missing`,
 * each name that resolves to no file. A module named by an expression is `external` with the
 * source `<computed>`: the graph cannot say what it loads.
 */
export function importGraph(root, entries) {
  const packages = workspacePackages(root);
  const files = new Set();
  const external = [];
  const missing = [];
  const visit = (path, from, line) => {
    if (files.has(path)) return;
    // A directory is no module: an import that names one loads whatever the resolver picks inside it, which the walk has not read.
    if (!statSync(join(root, path), { throwIfNoEntry: false })?.isFile()) {
      missing.push({ source: path, from, line });
      return;
    }
    files.add(path);
    if (!SOURCE.test(path)) return;
    for (const named of importsOf(parseSource(readFileSync(join(root, path), "utf8"), path))) {
      if (named.erased) continue;
      const { source, line: at } = named;
      if (source === undefined) external.push({ source: "<computed>", from: path, line: at });
      else if (source.startsWith(".")) visit(posix.normalize(posix.join(posix.dirname(path), source)), path, at);
      else {
        const pkg = packageOf(packages, source);
        const target = pkg?.exports[pkg.key];
        if (pkg === undefined) external.push({ source, from: path, line: at });
        else if (typeof target !== "string") missing.push({ source, from: path, line: at });
        else visit(posix.join(pkg.dir, target), path, at);
      }
    }
  };
  for (const entry of entries) visit(entry, "<entry>", 0);
  return { files: [...files].sort(), external, missing };
}
