// Types of `server-data.js`: the server data's identity and where it may live (review #4).

/**
 * This server data's current `server-id`, a lowercase ULID: created on first use, renewed when
 * the server data turns out to be a copy (`fin-store` `server_identity`). Throws `IO_ERROR`.
 */
export declare function serverId(serverData: string): string;

/**
 * Review #4: throws `SERVER_DATA_NOT_LOCAL` (details `{path, resolved, filesystem, override}`)
 * unless `path`, or its nearest existing ancestor with symlinks resolved, is on a known local
 * filesystem: not a network share, FUSE, sync folder or overlayfs. `FIN_ALLOW_NONLOCAL_SERVER_DATA=1`
 * accepts any.
 */
export declare function checkServerDataLocal(path: string): void;
