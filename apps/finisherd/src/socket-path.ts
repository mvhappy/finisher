// The Unix socket address limit, shared by the server's own socket (`transport.ts`) and the
// agent probes' listeners (`agent/codex/probe-proof.ts`): a leaf, so the probes need not load the
// transport.

/** The longest Unix socket path, in bytes: `sun_path` less its NUL (108 on Linux, 104 on macOS and the BSDs). */
export const maxSocketPathBytes = (platform: NodeJS.Platform): number => (platform === "linux" ? 107 : 103);
