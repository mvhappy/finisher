import type { CSSProperties } from "react";

/** The colour an agent branch takes. `master` is the person's own cut. */
export type Hue = "master" | "cyan" | "magenta" | "green" | "violet" | "red";

export const BRANCH_HUES: readonly Exclude<Hue, "master">[] = ["cyan", "magenta", "green", "violet", "red"];

const HUE_VAR: Record<Hue, string> = {
  master: "var(--color-master)",
  cyan: "var(--color-branch-cyan)",
  magenta: "var(--color-branch-magenta)",
  green: "var(--color-branch-green)",
  violet: "var(--color-branch-violet)",
  red: "var(--color-branch-red)",
};

/** Inline style that sets `--hue` for the element and its children. */
export function hueStyle(hue: Hue): CSSProperties {
  return { "--hue": HUE_VAR[hue] } as CSSProperties;
}

/** A stable hue for a branch name, so the same branch keeps its colour everywhere. */
export function hueForBranch(name: string): Exclude<Hue, "master"> {
  let sum = 0;
  for (let i = 0; i < name.length; i += 1) sum = (sum * 31 + name.charCodeAt(i)) >>> 0;
  return BRANCH_HUES[sum % BRANCH_HUES.length] ?? "cyan";
}
