// One `path` module per platform (shared by the CLI-home guard's modules, review 7D opt2 nit):
// no file system access, so the guard and its native tests load without fin-node.
import { type PlatformPath, posix, win32 } from "node:path";

export const pathForPlatform = (platform: NodeJS.Platform): PlatformPath => (platform === "win32" ? win32 : posix);

/**
 * A fully qualified path (#831): on Windows a drive letter and a separator (`C:\x`) or a UNC
 * share (`\\server\share`), never a drive-relative root (`\x`, which `win32.isAbsolute` takes
 * but a process resolves against its current drive) nor `C:x`; elsewhere a leading `/`.
 */
export const fullyQualified = (p: string, platform: NodeJS.Platform): boolean => (platform === "win32" ? /^[A-Za-z]:[\\/]/.test(p) || /^[\\/]{2}[^\\/]/.test(p) : p.startsWith("/"));
