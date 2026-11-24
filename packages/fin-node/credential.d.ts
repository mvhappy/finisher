// Types of `credential.js`: ending an agent/MCP credential for this process's store writes.

/**
 * Ends an `agent`/`mcp` credential (`"<kind>:<id>"`) for every store write of this process
 * (sub-project 5A Task 9): a write whose guard names it and has not committed yet is refused
 * with `CREDENTIAL_REVOKED` inside its transaction. Returns once every write already past that
 * check has committed, so none lands afterwards.
 */
export declare function endCredential(credential: string): void;
