// The kernel's own named definitions (fc §4.4 step 5), by alias kind, as far as TypeScript can
// reach them. Today that is fin-core's built-in caption presets: no generated list or fin-node
// export names them, so they are copied here and `customise-sources.test.ts` pins the copy to
// `crates/fin-core/src/captions/presets.rs`. The bundled saved prompts (the other kernel kind
// today) come from `agent/saved-prompts.ts` at each build; roles and skills are host files until
// 8J moves them into packs.

/** fin-core's built-in caption styles (`captions::presets()`), by id. */
export const KERNEL_CAPTION_PRESETS: ReadonlyArray<string> = ["preset:bold", "preset:clean", "preset:punch", "preset:subtitle"];
