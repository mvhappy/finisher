// Review answers as the wire carries them (#571): the item is `review` (`reviews` in a list) and a
// principal's `kind:id` is `principalId`. A handler called in-process still returns the in-memory
// names (`ReviewView`, `ReviewItem`); a call through a client sees these.
import type { CommentSchema, ReviewItemSchema, ReviewViewSchema } from "@finisher/contracts";
import type { ReviewPlan } from "@finisher/core-types";

export type WireReviewItem = typeof ReviewItemSchema.Encoded;
export type WireComment = typeof CommentSchema.Encoded;
export type WireReviewView = Omit<typeof ReviewViewSchema.Encoded, "plan"> & { readonly plan?: ReviewPlan };
