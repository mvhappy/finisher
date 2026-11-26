/** Lets every pending promise reaction run (a macrotask turn). */
export const flush = (): Promise<void> => new Promise((r) => setImmediate(r));
