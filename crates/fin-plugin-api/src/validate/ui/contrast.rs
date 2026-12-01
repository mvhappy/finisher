//! WCAG 2.x contrast lint for `ui.themes` (first-class spec §5.6, §9; plan 8K Task 4).
//!
//! Evaluates every foreground/background role pair in [`CONTRAST_PAIRS`] on each theme's resolved
//! token map (missing tokens filled from the theme's `base`), checking AA 4.5:1 for normal text
//! roles and 3.0:1 for large text (`fg-heading`) and UI roles. Low contrast is an install-plan
//! warning (`lowContrast {theme, roles, pairs}`), never a validation refusal.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::manifest::Manifest;
use crate::manifest::ui::themes::{ThemeContribution, resolve_theme_tokens};
use crate::manifest::ui::tokens::{TokenValue, base_tokens, parse_hex_color};

/// WCAG 2.x AA contrast minimum for normal text roles.
pub const AA_NORMAL_TEXT: f64 = 4.5;

/// WCAG 2.x AA contrast minimum for large text and non-text UI component roles.
pub const AA_LARGE_OR_UI: f64 = 3.0;

/// One foreground/background pair checked by the contrast lint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContrastPair {
    pub role: &'static str,
    pub against: &'static str,
    pub min_ratio: f64,
}

const fn pair(role: &'static str, against: &'static str, min_ratio: f64) -> ContrastPair {
    ContrastPair {
        role,
        against,
        min_ratio,
    }
}

/// Every foreground/background token pair checked at WCAG AA.
pub const CONTRAST_PAIRS: &[ContrastPair] = &[
    // Normal text roles (4.5:1).
    pair("fg-primary", "bg-canvas", AA_NORMAL_TEXT),
    pair("fg-primary", "bg-surface", AA_NORMAL_TEXT),
    pair("fg-primary", "bg-elevated", AA_NORMAL_TEXT),
    pair("fg-primary", "bg-sunken", AA_NORMAL_TEXT),
    pair("fg-primary", "bg-selected", AA_NORMAL_TEXT),
    pair("fg-secondary", "bg-canvas", AA_NORMAL_TEXT),
    pair("fg-secondary", "bg-surface", AA_NORMAL_TEXT),
    pair("fg-secondary", "bg-elevated", AA_NORMAL_TEXT),
    pair("fg-muted", "bg-canvas", AA_NORMAL_TEXT),
    pair("fg-muted", "bg-surface", AA_NORMAL_TEXT),
    pair("fg-on-accent", "accent-primary", AA_NORMAL_TEXT),
    // Large text role (3.0:1).
    pair("fg-heading", "bg-canvas", AA_LARGE_OR_UI),
    pair("fg-heading", "bg-surface", AA_LARGE_OR_UI),
    pair("fg-heading", "bg-elevated", AA_LARGE_OR_UI),
    // Non-text UI component roles (3.0:1).
    pair("border-default", "bg-surface", AA_LARGE_OR_UI),
    pair("border-strong", "bg-surface", AA_LARGE_OR_UI),
    pair("accent-primary", "bg-surface", AA_LARGE_OR_UI),
    pair("accent-hover", "bg-surface", AA_LARGE_OR_UI),
    pair("status-info", "bg-surface", AA_LARGE_OR_UI),
    pair("status-success", "bg-surface", AA_LARGE_OR_UI),
    pair("status-warning", "bg-surface", AA_LARGE_OR_UI),
    pair("timeline-playhead", "bg-sunken", AA_LARGE_OR_UI),
];

/// One failing foreground/background pair on a theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContrastIssue {
    pub role: String,
    pub against: String,
    pub ratio: f64,
    pub required: f64,
}

/// One `lowContrast` warning for a theme whose resolved tokens fail WCAG AA on at least one pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LowContrastWarning {
    /// Always `"lowContrast"`.
    pub code: String,
    pub theme: String,
    /// Unique failing foreground role names in [`CONTRAST_PAIRS`] order.
    pub roles: Vec<String>,
    /// Detailed failing pairs with measured and required contrast ratios.
    pub pairs: Vec<ContrastIssue>,
}

/// WCAG 2.1/2.2 relative luminance of an 8-bit sRGB colour `[r, g, b]` in `[0.0, 1.0]`.
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let linear = |c: u8| {
        let s = f64::from(c) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// Composites `fg` (`[r, g, b, a]`) over an opaque `backdrop` (`[r, g, b]`) in sRGB.
pub fn composite_over(fg: [u8; 4], backdrop: [u8; 3]) -> [u8; 3] {
    if fg[3] == 255 {
        return [fg[0], fg[1], fg[2]];
    }
    let alpha = f64::from(fg[3]) / 255.0;
    let blend = |f: u8, b: u8| -> u8 {
        (alpha * f64::from(f) + (1.0 - alpha) * f64::from(b))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        blend(fg[0], backdrop[0]),
        blend(fg[1], backdrop[1]),
        blend(fg[2], backdrop[2]),
    ]
}

/// Composites `bg` over `backdrop` when `bg` is translucent, then composites `fg` over the
/// resulting opaque background in sRGB, and returns the WCAG 2.x contrast ratio
/// `(L_lighter + 0.05) / (L_darker + 0.05)`.
pub fn contrast_ratio(fg: [u8; 4], bg: [u8; 4], backdrop: [u8; 3]) -> f64 {
    let bg_rgb = composite_over(bg, backdrop);
    let fg_rgb = composite_over(fg, bg_rgb);
    let l1 = relative_luminance(fg_rgb);
    let l2 = relative_luminance(bg_rgb);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Checks a single theme's resolved tokens against [`CONTRAST_PAIRS`].
///
/// Translucent backgrounds are composited over the theme's resolved `bg-canvas` (which itself
/// composites over the base palette's opaque `bg-canvas` when translucent) before scoring.
pub fn check_theme(theme: &ThemeContribution) -> Vec<ContrastIssue> {
    let resolved = resolve_theme_tokens(theme);
    let color = |name: &str| -> Option<[u8; 4]> {
        match resolved.get(name) {
            Some(TokenValue::String(s)) => parse_hex_color(s),
            _ => None,
        }
    };
    let base_canvas = match base_tokens(theme.base).get("bg-canvas") {
        Some(TokenValue::String(s)) => parse_hex_color(s)
            .map(|c| [c[0], c[1], c[2]])
            .unwrap_or([0, 0, 0]),
        _ => [0, 0, 0],
    };
    let canvas_rgb = color("bg-canvas")
        .map(|c| composite_over(c, base_canvas))
        .unwrap_or(base_canvas);
    let mut issues = Vec::new();
    for p in CONTRAST_PAIRS {
        let (Some(fg), Some(bg)) = (color(p.role), color(p.against)) else {
            continue;
        };
        let backdrop = if p.against == "bg-canvas" {
            base_canvas
        } else {
            canvas_rgb
        };
        let ratio = contrast_ratio(fg, bg, backdrop);
        if ratio < p.min_ratio {
            // Truncate down to two decimals so a failing ratio never rounds up to `required`.
            let reported = (ratio * 100.0).floor() / 100.0;
            issues.push(ContrastIssue {
                role: p.role.to_string(),
                against: p.against.to_string(),
                ratio: reported,
                required: p.min_ratio,
            });
        }
    }
    issues
}

/// One `lowContrast {theme, roles, pairs}` warning per theme in `m` that has at least one pair
/// below WCAG AA, in manifest order.
pub fn theme_warnings(m: &Manifest) -> Vec<LowContrastWarning> {
    let Some(themes) = m.contributes.ui.as_ref().and_then(|u| u.themes.as_ref()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for theme in themes {
        let pairs = check_theme(theme);
        if pairs.is_empty() {
            continue;
        }
        let mut seen = BTreeSet::new();
        let mut roles = Vec::new();
        for issue in &pairs {
            if seen.insert(issue.role.as_str()) {
                roles.push(issue.role.clone());
            }
        }
        out.push(LowContrastWarning {
            code: "lowContrast".to_string(),
            theme: theme.name.clone(),
            roles,
            pairs,
        });
    }
    out
}
