// A stage's name grammar (5D), alone, so that naming a call by the stages it runs (`agent/command-of.ts`,
// 8J Task 4 review) reads it without the library registry.
export const STAGE_NAME = /^[a-z][a-zA-Z0-9.:-]{0,63}$/;
