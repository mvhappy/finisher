//! Closed theme token table, the locked token set, and built-in base theme palettes
//! (first-class spec §5.6, §5.16; plan 8K Task 4, Decided here 2).
//!
//! Token role names are kebab-case semantic identifiers (`[a-z][a-z0-9-]*`) so panel injection
//! writes `--fin-<role>` directly without mapping through client framework names. Locked tokens
//! (trust dialogs, plugin attribution chrome, destructive actions, focus rings) are disjoint from
//! [`TOKEN_ROLES`], cannot be themed, and are never injected into panel documents.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::themes::ThemeBase;

/// High-level group of a themeable token role (fc §5.6).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum TokenCategory {
    Color,
    Typography,
    Radius,
    Density,
    Motion,
}

/// Value grammar a token role accepts.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum TokenKind {
    /// Hex sRGB (`#rrggbb` or `#rrggbbaa`); never CSS functions or URLs.
    Color,
    /// Single font family name from an installed or declared font catalog; never a URL or CSS list.
    FontFamily,
    /// Non-negative density-unit length (`f64`).
    Dimension,
    /// Unitless scale/ratio (`f64`).
    Ratio,
    /// Animation duration in milliseconds (`f64`).
    DurationMs,
    /// Boolean flag (`bool`).
    Bool,
}

/// Why a token is locked and unthemeable (fc §5.6, §5.16, U5).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LockedCategory {
    TrustDialog,
    AttributionChrome,
    Destructive,
    FocusRing,
}

/// One themeable role in the closed seed table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenRole {
    pub name: &'static str,
    pub category: TokenCategory,
    pub kind: TokenKind,
}

/// One locked token role that plugins cannot override and panels never receive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LockedToken {
    pub name: &'static str,
    pub category: LockedCategory,
}

/// A value assigned to a theme token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TokenValue {
    Bool(bool),
    Number(f64),
    String(String),
}

const fn role(name: &'static str, category: TokenCategory, kind: TokenKind) -> TokenRole {
    TokenRole {
        name,
        category,
        kind,
    }
}

const fn locked(name: &'static str, category: LockedCategory) -> LockedToken {
    LockedToken { name, category }
}

/// The closed seed table of themeable tokens (preview, fc §3.14, §5.6, Decided here 2).
pub const TOKEN_ROLES: &[TokenRole] = &[
    // Colour roles: surfaces and backgrounds.
    role("bg-canvas", TokenCategory::Color, TokenKind::Color),
    role("bg-surface", TokenCategory::Color, TokenKind::Color),
    role("bg-elevated", TokenCategory::Color, TokenKind::Color),
    role("bg-sunken", TokenCategory::Color, TokenKind::Color),
    role("bg-hover", TokenCategory::Color, TokenKind::Color),
    role("bg-selected", TokenCategory::Color, TokenKind::Color),
    // Colour roles: text and foregrounds.
    role("fg-primary", TokenCategory::Color, TokenKind::Color),
    role("fg-secondary", TokenCategory::Color, TokenKind::Color),
    role("fg-muted", TokenCategory::Color, TokenKind::Color),
    role("fg-heading", TokenCategory::Color, TokenKind::Color),
    role("fg-on-accent", TokenCategory::Color, TokenKind::Color),
    // Colour roles: borders and dividers.
    role("border-subtle", TokenCategory::Color, TokenKind::Color),
    role("border-default", TokenCategory::Color, TokenKind::Color),
    role("border-strong", TokenCategory::Color, TokenKind::Color),
    // Colour roles: accent and non-destructive status.
    role("accent-primary", TokenCategory::Color, TokenKind::Color),
    role("accent-hover", TokenCategory::Color, TokenKind::Color),
    role("status-info", TokenCategory::Color, TokenKind::Color),
    role("status-success", TokenCategory::Color, TokenKind::Color),
    role("status-warning", TokenCategory::Color, TokenKind::Color),
    // Colour roles: timeline and media semantics.
    role("timeline-playhead", TokenCategory::Color, TokenKind::Color),
    role(
        "timeline-clip-video",
        TokenCategory::Color,
        TokenKind::Color,
    ),
    role(
        "timeline-clip-audio",
        TokenCategory::Color,
        TokenKind::Color,
    ),
    role(
        "timeline-clip-caption",
        TokenCategory::Color,
        TokenKind::Color,
    ),
    // Typography scale.
    role("font-ui", TokenCategory::Typography, TokenKind::FontFamily),
    role(
        "font-mono",
        TokenCategory::Typography,
        TokenKind::FontFamily,
    ),
    role(
        "font-size-xs",
        TokenCategory::Typography,
        TokenKind::Dimension,
    ),
    role(
        "font-size-sm",
        TokenCategory::Typography,
        TokenKind::Dimension,
    ),
    role(
        "font-size-md",
        TokenCategory::Typography,
        TokenKind::Dimension,
    ),
    role(
        "font-size-lg",
        TokenCategory::Typography,
        TokenKind::Dimension,
    ),
    role(
        "font-size-xl",
        TokenCategory::Typography,
        TokenKind::Dimension,
    ),
    role(
        "font-line-height",
        TokenCategory::Typography,
        TokenKind::Ratio,
    ),
    // Corner radii (density units).
    role("radius-sm", TokenCategory::Radius, TokenKind::Dimension),
    role("radius-md", TokenCategory::Radius, TokenKind::Dimension),
    role("radius-lg", TokenCategory::Radius, TokenKind::Dimension),
    // Density scale and spacing (density units).
    role("density-scale", TokenCategory::Density, TokenKind::Ratio),
    role("density-gap", TokenCategory::Density, TokenKind::Dimension),
    role(
        "density-padding",
        TokenCategory::Density,
        TokenKind::Dimension,
    ),
    // Motion.
    role(
        "motion-duration-fast-ms",
        TokenCategory::Motion,
        TokenKind::DurationMs,
    ),
    role(
        "motion-duration-normal-ms",
        TokenCategory::Motion,
        TokenKind::DurationMs,
    ),
    role("motion-reduced", TokenCategory::Motion, TokenKind::Bool),
];

/// Locked tokens the shell owns exclusively (fc §5.6, §5.16, U5).
pub const LOCKED_TOKENS: &[LockedToken] = &[
    locked("trust-dialog-bg", LockedCategory::TrustDialog),
    locked("trust-dialog-fg", LockedCategory::TrustDialog),
    locked("trust-dialog-border", LockedCategory::TrustDialog),
    locked("attribution-bg", LockedCategory::AttributionChrome),
    locked("attribution-fg", LockedCategory::AttributionChrome),
    locked("attribution-border", LockedCategory::AttributionChrome),
    locked("destructive-bg", LockedCategory::Destructive),
    locked("destructive-fg", LockedCategory::Destructive),
    locked("destructive-border", LockedCategory::Destructive),
    locked("focus-ring", LockedCategory::FocusRing),
    locked("focus-ring-offset", LockedCategory::FocusRing),
];

/// Built-in font catalog family names (`crates/fin-fonts/catalog/catalog.json`), used as the
/// default when pure validation runs without linking `fin-fonts`.
pub const BUILTIN_FONT_FAMILIES: &[&str] = &[
    "Inter",
    "Inter Variable",
    "Noto Sans",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
    "Noto Sans CJK",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK HK",
    "Noto Sans Mono CJK JP",
    "Noto Sans Mono CJK KR",
    "Noto Sans Mono CJK SC",
    "Noto Sans Mono CJK TC",
    "Noto Sans Mono CJK HK",
    "Noto Color Emoji",
];

/// Looks up a themeable token role by name.
pub fn token_role(name: &str) -> Option<&'static TokenRole> {
    TOKEN_ROLES.iter().find(|r| r.name == name)
}

/// Looks up a locked token by name.
pub fn locked_token(name: &str) -> Option<&'static LockedToken> {
    LOCKED_TOKENS.iter().find(|t| t.name == name)
}

/// Whether `name` is a locked token.
pub fn is_locked_token(name: &str) -> bool {
    locked_token(name).is_some()
}

/// Parses `#rrggbb` (alpha = 255) or `#rrggbbaa` into `[r, g, b, a]`.
pub fn parse_hex_color(s: &str) -> Option<[u8; 4]> {
    let hex = s.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let r = byte(0)?;
    let g = byte(2)?;
    let b = byte(4)?;
    let a = if hex.len() == 8 { byte(6)? } else { 0xff };
    Some([r, g, b, a])
}

/// Whether a string contains CSS syntax, selectors, or URLs (refused everywhere in themes, fc §5.6).
pub fn is_css_or_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let markers = [
        "url(",
        "http://",
        "https://",
        "data:",
        "file:",
        "javascript:",
        "@import",
        "@font-face",
        "var(",
        "calc(",
        "expression(",
        "/*",
        "*/",
        "//",
    ];
    markers.iter().any(|m| lower.contains(m))
        || s.contains('{')
        || s.contains('}')
        || s.contains(';')
}

/// Why a token's value fails [`check_token_value`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenValueProblem {
    CssOrUrl,
    InvalidValue(&'static str),
}

/// The longest font-family token, in characters (Unicode scalar values, not UTF-8 bytes; fc §5.6).
pub const MAX_FONT_FAMILY_CHARS: usize = 128;

/// Validates a token value against its role's [`TokenKind`] and bounds.
pub fn check_token_value(role: &TokenRole, value: &TokenValue) -> Result<(), TokenValueProblem> {
    if let TokenValue::String(s) = value
        && is_css_or_url(s)
    {
        return Err(TokenValueProblem::CssOrUrl);
    }
    match role.kind {
        TokenKind::Color => match value {
            TokenValue::String(s) if parse_hex_color(s).is_some() => Ok(()),
            _ => Err(TokenValueProblem::InvalidValue(
                "expected a hex colour (#rrggbb or #rrggbbaa)",
            )),
        },
        TokenKind::FontFamily => match value {
            TokenValue::String(s) => {
                if s.is_empty()
                    || s.chars().count() > MAX_FONT_FAMILY_CHARS
                    || s.contains(',')
                    || s.chars().any(|c| c.is_control())
                {
                    Err(TokenValueProblem::InvalidValue(
                        "expected a single font family name (1..=128 characters, no comma or control character)",
                    ))
                } else {
                    Ok(())
                }
            }
            _ => Err(TokenValueProblem::InvalidValue(
                "expected a font family name string",
            )),
        },
        TokenKind::Dimension => {
            let (min, max) = if role.name.starts_with("font-size-") {
                (8.0, 48.0)
            } else {
                (0.0, 64.0)
            };
            match value {
                TokenValue::Number(n) if n.is_finite() && *n >= min && *n <= max => Ok(()),
                _ => Err(TokenValueProblem::InvalidValue(
                    "expected a finite number within density-unit bounds",
                )),
            }
        }
        TokenKind::Ratio => {
            let (min, max) = if role.name == "density-scale" {
                (0.75, 1.5)
            } else {
                (1.0, 2.5)
            };
            match value {
                TokenValue::Number(n) if n.is_finite() && *n >= min && *n <= max => Ok(()),
                _ => Err(TokenValueProblem::InvalidValue(
                    "expected a finite ratio within bounds",
                )),
            }
        }
        TokenKind::DurationMs => match value {
            TokenValue::Number(n) if n.is_finite() && (0.0..=2000.0).contains(n) => Ok(()),
            _ => Err(TokenValueProblem::InvalidValue(
                "expected a finite duration in 0..=2000 ms",
            )),
        },
        TokenKind::Bool => match value {
            TokenValue::Bool(_) => Ok(()),
            _ => Err(TokenValueProblem::InvalidValue("expected a boolean")),
        },
    }
}

/// Complete base token map for `dark` or `light` (never includes locked tokens; passes WCAG AA).
pub fn base_tokens(base: ThemeBase) -> BTreeMap<String, TokenValue> {
    let mut m = BTreeMap::new();
    let mut s = |k: &str, v: &str| {
        m.insert(k.to_string(), TokenValue::String(v.to_string()));
    };
    match base {
        ThemeBase::Dark => {
            s("bg-canvas", "#111318");
            s("bg-surface", "#181b22");
            s("bg-elevated", "#222630");
            s("bg-sunken", "#0d0f13");
            s("bg-hover", "#2a2f3b");
            s("bg-selected", "#1f3352");
            s("fg-primary", "#f0f2f7");
            s("fg-secondary", "#b6becd");
            s("fg-muted", "#8f99ad");
            s("fg-heading", "#ffffff");
            s("fg-on-accent", "#0b0d12");
            s("border-subtle", "#2d323e");
            s("border-default", "#687285");
            s("border-strong", "#8c96ab");
            s("accent-primary", "#4c8bf5");
            s("accent-hover", "#6ca0f8");
            s("status-info", "#5aa0f8");
            s("status-success", "#3cc27a");
            s("status-warning", "#e5a93c");
            s("timeline-playhead", "#f25f5c");
            s("timeline-clip-video", "#3a6ea5");
            s("timeline-clip-audio", "#2e8b6e");
            s("timeline-clip-caption", "#8b5fbf");
        }
        ThemeBase::Light => {
            s("bg-canvas", "#f7f8fa");
            s("bg-surface", "#ffffff");
            s("bg-elevated", "#f0f2f6");
            s("bg-sunken", "#e7eaf0");
            s("bg-hover", "#e3e7ef");
            s("bg-selected", "#dbe8fd");
            s("fg-primary", "#12151c");
            s("fg-secondary", "#3f4756");
            s("fg-muted", "#596273");
            s("fg-heading", "#0b0d12");
            s("fg-on-accent", "#ffffff");
            s("border-subtle", "#d8dde6");
            s("border-default", "#7c8596");
            s("border-strong", "#4b5363");
            s("accent-primary", "#1d5bbf");
            s("accent-hover", "#174999");
            s("status-info", "#1864ab");
            s("status-success", "#1b7a46");
            s("status-warning", "#995c00");
            s("timeline-playhead", "#c92a2a");
            s("timeline-clip-video", "#2b6cb0");
            s("timeline-clip-audio", "#276749");
            s("timeline-clip-caption", "#6b46c1");
        }
    }
    s("font-ui", "Inter");
    s("font-mono", "Noto Sans Mono CJK SC");
    let mut n = |k: &str, v: f64| {
        m.insert(k.to_string(), TokenValue::Number(v));
    };
    n("font-size-xs", 11.0);
    n("font-size-sm", 12.0);
    n("font-size-md", 14.0);
    n("font-size-lg", 16.0);
    n("font-size-xl", 20.0);
    n("font-line-height", 1.4);
    n("radius-sm", 4.0);
    n("radius-md", 6.0);
    n("radius-lg", 10.0);
    n("density-scale", 1.0);
    n("density-gap", 8.0);
    n("density-padding", 12.0);
    n("motion-duration-fast-ms", 120.0);
    n("motion-duration-normal-ms", 200.0);
    m.insert("motion-reduced".to_string(), TokenValue::Bool(false));
    m
}
