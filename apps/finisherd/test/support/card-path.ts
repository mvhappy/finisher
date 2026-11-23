// A resolved path as a file tool's card and its lift key name it (`path-rules.ts` "Lifts", #485):
// on Windows spelled with `/`, which a rule can hold; elsewhere as resolved.
export const cardPath = (p: string): string => (process.platform === "win32" ? p.replaceAll("\\", "/") : p);
