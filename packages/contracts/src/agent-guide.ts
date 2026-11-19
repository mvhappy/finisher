// `agent.guide` (plan 7G Task 8, Decision 16): the server's bundled skill topics, which
// `fin guide [<topic>]` prints. Without a topic, the caller's list (a session's role's topics, a
// person's: every topic); with one, its text. Both carry `serverVersion`, which versions the set.
// A topic no file names is `GUIDE_TOPIC_UNKNOWN {topic, topics}`.
import { Schema } from "effect";

/** Any name: one no file has is `GUIDE_TOPIC_UNKNOWN` with the list, not a schema refusal. */
export const AgentGuidePayload = Schema.Struct({ projectId: Schema.String, topic: Schema.optionalKey(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(200))) });

export const GuideTopicEntry = Schema.Struct({ slug: Schema.String, title: Schema.String, summary: Schema.String });
export const GuideTopic = Schema.Struct({ slug: Schema.String, title: Schema.String, version: Schema.Number, text: Schema.String });

export const AgentGuideSuccess = Schema.Union([
  Schema.Struct({ serverVersion: Schema.String, topics: Schema.Array(GuideTopicEntry) }),
  Schema.Struct({ serverVersion: Schema.String, topic: GuideTopic }),
]);
