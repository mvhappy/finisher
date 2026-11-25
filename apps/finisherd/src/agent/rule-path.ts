// How a rule spells a path (#485, #756): the kernel-resolved real path, on Windows with `/` (no
// Windows file name holds one, and `RuleCommand` has no `\`), elsewhere exactly as it is (`\` is a
// file-name character on Linux and macOS, never rewritten). A command's text is never rewritten.

/** `path` as a rule holds it on `platform` (module docs). */
export const rulePath = (path: string, platform: NodeJS.Platform): string => (platform === "win32" ? path.replaceAll("\\", "/") : path);
