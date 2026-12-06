// The shell's tool names, a leaf module so `remember-scopes.ts` can read them without importing
// `permissions.ts` (which imports `approvals/index.ts`, which imports `remember-scopes.ts`).

/** The shell's names (AM-7, 7D Task 20): Claude Code's `Bash` and Codex's `shell`. */
export const SHELL_TOOLS: readonly string[] = ["Bash", "shell"];
