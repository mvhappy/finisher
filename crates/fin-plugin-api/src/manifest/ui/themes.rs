//! `ui.themes` contributions and the consumer of 8I's class-V key `ui.theme`
//! (first-class spec §4.3, §5.6; plan 8K Task 4).
//!
//! A theme declares a `name`, a `base` palette (`light` or `dark`), an optional `title` message
//! key, and a partial or complete map of `tokens` over [`super::tokens::TOKEN_ROLES`]. Any token
//! omitted from `tokens` falls back to [`super::tokens::base_tokens`].

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tokens::{TokenValue, base_tokens, token_role};
use crate::customise::check_value;

/// Base palette a theme inherits omitted tokens from (fc §5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ThemeBase {
    Light,
    Dark,
}

/// One theme entry under `contributes.ui.themes` (fc §5.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemeContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// Optional message key in the plugin's `en` catalogue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Base palette (`light` or `dark`); missing tokens fall back to it.
    pub base: ThemeBase,
    /// Token overrides over [`super::tokens::TOKEN_ROLES`].
    #[serde(default)]
    pub tokens: BTreeMap<String, TokenValue>,
}

/// Resolves `theme`'s complete token map by overlaying its valid themeable tokens onto
/// [`base_tokens`]`(theme.base)`. Unknown and locked tokens are never copied into the result.
pub fn resolve_theme_tokens(theme: &ThemeContribution) -> BTreeMap<String, TokenValue> {
    let mut resolved = base_tokens(theme.base);
    for (k, v) in &theme.tokens {
        if token_role(k).is_some() {
            resolved.insert(k.clone(), v.clone());
        }
    }
    resolved
}

/// An installed theme offered to the consumer of 8I's class-V key `ui.theme`.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledTheme<'a> {
    /// Qualified id (`@<publisher>/<pack>:<name>`), or a bare name for a bundled default.
    pub id: String,
    pub theme: &'a ThemeContribution,
}

/// Why [`resolve_ui_theme`] fell back to the built-in base theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ThemeFallbackReason {
    /// `ui.theme` was unset (`None` or `null`).
    Unset,
    /// `ui.theme`'s value failed [`check_value`].
    InvalidRef,
    /// No installed theme matched the requested ref.
    UnknownRef,
}

/// The resolved active theme for a client or project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedTheme {
    /// Selected theme id, or `None` when falling back to the built-in base theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// The `ui.theme` ref requested (retained when falling back so callers can report it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    pub base: ThemeBase,
    /// Complete token map (missing tokens filled from `base`; never includes locked tokens).
    pub tokens: BTreeMap<String, TokenValue>,
    /// Present when the built-in base theme was used instead of a named theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<ThemeFallbackReason>,
}

/// Consumer of 8I's class-V key `ui.theme` (fc §4.3, §5.6; plan 8K Task 4).
///
/// Resolves `key_value` (the winning layer's value for `ui.theme`, e.g. from a trusted `project`
/// layer) against `installed`. Falls back to `default_base` when unset, malformed, or unknown,
/// recording the reason in [`ResolvedTheme::fallback`].
pub fn resolve_ui_theme(
    key_value: Option<&Value>,
    installed: &[InstalledTheme<'_>],
    default_base: ThemeBase,
) -> ResolvedTheme {
    let fallback = |reason: ThemeFallbackReason, requested: Option<String>| ResolvedTheme {
        selected: None,
        requested,
        base: default_base,
        tokens: base_tokens(default_base),
        fallback: Some(reason),
    };
    let Some(val) = key_value.filter(|v| !v.is_null()) else {
        return fallback(ThemeFallbackReason::Unset, None);
    };
    if check_value("ui.theme", val).is_err() {
        return fallback(
            ThemeFallbackReason::InvalidRef,
            val.as_str().map(str::to_string),
        );
    }
    let Some(ref_str) = val.as_str() else {
        return fallback(ThemeFallbackReason::InvalidRef, None);
    };
    if let Some(found) = installed.iter().find(|t| t.id == ref_str) {
        ResolvedTheme {
            selected: Some(found.id.clone()),
            requested: Some(ref_str.to_string()),
            base: found.theme.base,
            tokens: resolve_theme_tokens(found.theme),
            fallback: None,
        }
    } else {
        fallback(ThemeFallbackReason::UnknownRef, Some(ref_str.to_string()))
    }
}
