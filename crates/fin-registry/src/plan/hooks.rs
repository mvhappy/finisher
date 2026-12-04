//! What a code plugin's hook handlers can do to an agent's work, said in the plan (8J Task 14;
//! plugins-first-class §4.6, §6.3, §9): `blockingHooks {handlers: [{event, handler, onTimeout}]}`
//! lists each handler on an event whose `block` refuses the action, with the policy a failure of
//! the handler follows, and `addsAgentContext {events}` names the events whose handlers may
//! answer `context`, text the host puts in front of an agent beside a person's words.

use fin_plugin_api::Manifest;
use fin_plugin_api::protocol::{HookClass, HookEvent, HookOnTimeout};
use serde_json::json;

use super::PlanWarning;

/// The two warnings for `m`'s handlers, in that order; none for a plugin without handlers or
/// whose handlers cannot refuse anything.
pub(super) fn warnings(m: &Manifest) -> Vec<PlanWarning> {
    let hooks = m.contributes.hooks.as_deref().unwrap_or_default();
    let mut out = Vec::new();
    // A handler that refuses (`BlockingBefore`; `PostCommand` cannot undo its command, and the
    // rest ignore a block). Its policy is the one the host applies, not the one it asks for: an
    // absent `onTimeout` blocks, and `PreMerge` and `PreRender` block whatever it says.
    let handlers: Vec<_> = hooks
        .iter()
        .filter(|h| h.event.class() == HookClass::BlockingBefore)
        .map(|h| {
            let allow =
                h.on_timeout == Some(HookOnTimeout::Allow) && !h.event.plugin_always_closed();
            json!({
                "event": h.event.name(),
                "handler": h.handler,
                "onTimeout": if allow { "allow" } else { "block" },
            })
        })
        .collect();
    if !handlers.is_empty() {
        out.push(PlanWarning::new(
            "blockingHooks",
            json!({ "handlers": handlers }),
        ));
    }
    // Any handler may answer `context`: each event once, in the host's order.
    let events: Vec<&str> = HookEvent::ALL
        .into_iter()
        .filter(|e| hooks.iter().any(|h| h.event == *e))
        .map(HookEvent::name)
        .collect();
    if !events.is_empty() {
        out.push(PlanWarning::new(
            "addsAgentContext",
            json!({ "events": events }),
        ));
    }
    out
}
