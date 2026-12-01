// One `path` module per platform (shared by the CLI-home guard's modules, review 7D opt2 nit):
// no file system access, so the guard and its native tests load without fin-node.
import { type PlatformPath, posix, win32 } from "node:path";

export const pathForPlatform = (platform: NodeJS.Platform): PlatformPath => (platform === "win32" ? win32 : posix);

/** A verbatim volume root (`\\?\Volume{GUID}\`, a home on a drive with no letter): the GUID in its exact shape. */
const VOLUME = /^\\\\\?\\Volume\{[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}\}\\/;

/**
 * A fully qualified path (#831): on Windows a drive letter and a separator (`C:\x`, `C:/x`), a UNC
 * share with a server and a share (`\\server\share[\…]`), or a verbatim path with a drive and a
 * separator (`\\?\C:\…`), a verbatim UNC share (`\\?\UNC\server\share[\…]`) or a verbatim volume
 * root (`\\?\Volume{GUID}\…`). Never a drive-relative root (`\x`, which `win32.isAbsolute` takes
 * but a process resolves against its current drive), `C:x`, a server without a share, a verbatim
 * drive or volume without its root separator, nor a device path (`\\.\…`: no CLI home is one, so
 * it is refused outright). Elsewhere a leading `/`.
 */
export function fullyQualified(p: string, platform: NodeJS.Platform): boolean {
  if (platform !== "win32") return p.startsWith("/");
  if (/^[A-Za-z]:[\\/]/.test(p)) return true;
  if (/^\\\\\?\\/.test(p)) return /^\\\\\?\\[A-Za-z]:\\/.test(p) || /^\\\\\?\\UNC\\[^\\]+\\[^\\]+(\\|$)/i.test(p) || VOLUME.test(p);
  if (/^[\\/]{2}\.[\\/]/.test(p)) return false;
  return /^[\\/]{2}[^\\/]+[\\/][^\\/]+([\\/]|$)/.test(p);
}
