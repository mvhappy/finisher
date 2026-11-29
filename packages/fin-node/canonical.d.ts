// Types of `canonical.js`: the content hash of an agent definition.

/**
 * The SHA-256 (64 lower-case hex digits) of the JSON text's RFC 8785 (JCS) canonical form,
 * UTF-8 (`fin_plugin_api::canonical_sha256`; plugins-first-class spec §4.1, 8J Decision 7): a
 * role's or saved prompt's content hash. `INVALID_REQUEST {reason: notJson | duplicateKey}`.
 */
export declare function canonicalSha256(json: string): string;
