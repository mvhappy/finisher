//! `fin guide [<topic>]` (plan 7G Task 8, Decision 16): the skill topics the server bundles.
//! Without a topic, the caller's list (a session's role's topics; a person's: every topic), each
//! `{slug, title, summary}`; with one, its text (`{slug, title, revision, text}`). Both answers
//! carry `serverVersion`, which versions the topic set. A topic no file names is
//! `GUIDE_TOPIC_UNKNOWN {topic, topics}` (exit 3). Neither a write nor a change: one
//! `agent.guide` read, so offline it is `SERVER_UNAVAILABLE`.

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::output::unavailable;

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuideArgs {
    /// The topic's slug (`fin guide` lists them); none: the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

/// The `agent.guide` payload (without `projectId`, which the backend adds).
pub fn payload(a: &GuideArgs) -> Value {
    match &a.topic {
        Some(t) => json!({ "topic": t }),
        None => json!({}),
    }
}

pub fn run(backend: &dyn Backend, a: &GuideArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "agent.guide" }))
                .with_fix("the guide topics are the server's: start finisherd and run it again"),
        );
    }
    backend.project_call("agent.guide", payload(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_names_the_topic_only_when_given() {
        let none = GuideArgs { topic: None };
        assert_eq!(payload(&none), json!({}));
        let one = GuideArgs {
            topic: Some("trim-and-ripple".into()),
        };
        assert_eq!(payload(&one), json!({ "topic": "trim-and-ripple" }));
    }

    #[test]
    fn an_unknown_topic_is_a_validation_refusal() {
        assert_eq!(crate::output::exit_code("GUIDE_TOPIC_UNKNOWN", None), 3);
    }
}
