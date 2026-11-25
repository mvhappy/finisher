// `agent.guide` (plan 7G Task 8, Decision 16): the server's bundled skill topics, which
// `fin guide [<topic>]` prints. Without a topic, the caller's list (a session's role's topics, a
// person's: every topic); with one, its text. Both carry `serverVersion`, which versions the set,
// and `kind` (`list` or `topic`), the union's tag (#571).
// A topic no file names is `GUIDE_TOPIC_UNKNOWN {topic, topics}`.
import { Schema } from "effect";

/** Any name: one no file has is `GUIDE_TOPIC_UNKNOWN` with the list, not a schema refusal. */
export const AgentGuidePayload = Schema.Struct({ projectId: Schema.String, topic: Schema.optionalKey(Schema.String.check(Schema.isMinLength(1))) });

export const GuideTopicEntry = Schema.Struct({ slug: Schema.String, title: Schema.String, summary: Schema.String });
/** `revision`: the topic file's `version`. */
export const GuideTopic = Schema.Struct({ slug: Schema.String, title: Schema.String, revision: Schema.Number, text: Schema.String });

export const AgentGuideSuccess = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("list"), serverVersion: Schema.String, topics: Schema.Array(GuideTopicEntry) }),
  Schema.Struct({ kind: Schema.Literal("topic"), serverVersion: Schema.String, topic: GuideTopic }),
]);
