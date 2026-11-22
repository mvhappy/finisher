// A plugin process's temp as the test sees it (sp8b Task 16, #444): its key's private temp
// directory, except in a Windows AppContainer, where Windows rewrites `TEMP` to
// `<LOCALAPPDATA>\Packages\<container>\AC\Temp` and the plan puts that `LOCALAPPDATA` inside
// the key's temp, so the plugin's temp is still the key's own, below it.
import { sep } from "node:path";
import { expect } from "vitest";

/** `actual` is `keyTmp`, or (Windows, a confined process) its container's temp inside it. */
export function expectKeyTmp(actual: unknown, keyTmp: string): void {
  if (process.platform === "win32" && actual !== keyTmp) {
    expect(String(actual).toLowerCase().startsWith(`${keyTmp}${sep}`.toLowerCase()), `${String(actual)} inside ${keyTmp}`).toBe(true);
    expect(String(actual)).toMatch(/\\AC\\Temp$/i);
    return;
  }
  expect(actual).toBe(keyTmp);
}
