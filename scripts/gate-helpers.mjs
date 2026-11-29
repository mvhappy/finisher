import { mkdtempSync, mkdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { after } from "node:test";

// Every fixture root of a test file, removed once its tests are done (the gate tests used to
// leave one `fin-gate-*` folder per fixture in the temp dir).
const roots = [];
after(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

export function fixtureRoot(files) {
  // The real path: macOS's tmpdir() is /var/..., a link to /private/var, and scripts that resolve
  // their own root would see fixture paths as outside it.
  const root = mkdtempSync(join(realpathSync(tmpdir()), "fin-gate-"));
  roots.push(root);
  for (const [path, content] of Object.entries(files)) {
    const full = join(root, path);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, content);
  }
  return root;
}

/**
 * Whether this process can make symbolic links: not on Windows without the symlink privilege or
 * Developer Mode (#689). Tests that need a link take `{ skip: NO_LINKS }`.
 */
function canLink() {
  const dir = mkdtempSync(join(tmpdir(), "fin-gate-link-"));
  try {
    writeFileSync(join(dir, "t"), "");
    symlinkSync(join(dir, "t"), join(dir, "l"));
    return true;
  } catch {
    return false;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
/** `false`, or why a test that makes symbolic links is skipped here. */
export const NO_LINKS = canLink() ? false : "symbolic links need the symlink privilege or Developer Mode here";

export function lines(n) {
  return Array.from({ length: n }, (_, i) => `// line ${i + 1}`).join("\n") + "\n";
}

export function runGate(script, args, { env } = {}) {
  const result = spawnSync(process.execPath, [fileURLToPath(new URL(script, import.meta.url)), ...args], {
    encoding: "utf8",
    env,
  });
  return { code: result.status, out: result.stdout + result.stderr };
}
