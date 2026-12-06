//! Validation of `contributes.ui.themes` (first-class spec §5.6, §5.16; plan 8K Task 4).
//!
//! Refuses:
//! - invalid or duplicate theme names (`themeName`, `duplicateTheme`),
//! - locked tokens (`tokenLocked`),
//! - unknown tokens outside [`crate::manifest::ui::tokens::TOKEN_ROLES`] (`tokenUnknown`),
//! - CSS syntax, selectors or URLs anywhere in token values (`tokenCssOrUrl`),
//! - out-of-type or out-of-range token values (`tokenValue`),
//! - font families absent from installed and manifest-declared font catalogs (`fontFamilyUnknown`).
//!
//! Contrast below WCAG AA is not a validation refusal; it is an install-plan warning emitted by
//! [`super::contrast::theme_warnings`].

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::content_ref::is_content_name;
use crate::manifest::Manifest;
use crate::manifest::ui::tokens::{
    TokenKind, TokenValue, TokenValueProblem, check_token_value, locked_token, token_role,
};
use crate::validate::{Host, Invalid, PackageFiles, ValidateCtx};

const THEMES: &str = "/contributes/ui/themes";

/// Without a host, font families are not checked (they are the host's and the package's).
pub(super) fn check(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    let Some(themes) = m.contributes.ui.as_ref().and_then(|u| u.themes.as_ref()) else {
        return;
    };
    let font_families = host.map(|h| available_font_families(m, h.files, h.ctx));
    let mut seen: BTreeMap<&str, String> = BTreeMap::new();
    for (i, theme) in themes.iter().enumerate() {
        let at = format!("{THEMES}/{i}");
        let name_at = format!("{at}/name");
        if !is_content_name(&theme.name) {
            out.push(Invalid::manifest(
                &name_at,
                "themeName",
                format!(
                    "{:?} is not a theme name ([a-z0-9][a-z0-9-]{{0,63}})",
                    theme.name
                ),
            ));
        } else if let Some(first) = seen.insert(theme.name.as_str(), name_at.clone()) {
            out.push(
                Invalid::manifest(
                    &name_at,
                    "duplicateTheme",
                    format!("theme {:?} is also {first}", theme.name),
                )
                .with("name", theme.name.as_str()),
            );
        }
        for (key, value) in &theme.tokens {
            let ptr = format!("{at}/tokens/{}", escape_pointer(key));
            if let Some(locked) = locked_token(key) {
                out.push(
                    Invalid::manifest(
                        &ptr,
                        "tokenLocked",
                        format!("token {key:?} is locked by the shell and cannot be themed"),
                    )
                    .with("token", key.as_str())
                    .with(
                        "category",
                        serde_json::to_value(locked.category).unwrap_or(Value::Null),
                    ),
                );
                continue;
            }
            let Some(role) = token_role(key) else {
                out.push(
                    Invalid::manifest(
                        &ptr,
                        "tokenUnknown",
                        format!("token {key:?} is not in the closed theme token table"),
                    )
                    .with("token", key.as_str()),
                );
                continue;
            };
            match check_token_value(role, value) {
                Ok(()) => {}
                Err(TokenValueProblem::CssOrUrl) => {
                    out.push(
                        Invalid::manifest(
                            &ptr,
                            "tokenCssOrUrl",
                            format!("token {key:?} may not contain CSS syntax, selectors or URLs"),
                        )
                        .with("token", key.as_str()),
                    );
                    continue;
                }
                Err(TokenValueProblem::InvalidValue(why)) => {
                    out.push(
                        Invalid::manifest(&ptr, "tokenValue", format!("token {key:?}: {why}"))
                            .with("token", key.as_str()),
                    );
                    continue;
                }
            }
            if role.kind == TokenKind::FontFamily
                && let TokenValue::String(family) = value
                && let Some(font_families) = &font_families
                && !font_families.contains(family.as_str())
            {
                out.push(
                    Invalid::manifest(
                        &ptr,
                        "fontFamilyUnknown",
                        format!(
                            "font family {family:?} is not in any installed or declared font catalog"
                        ),
                    )
                    .with("token", key.as_str())
                    .with("family", family.as_str()),
                );
            }
        }
    }
}

/// Installed font catalog families (`ctx.content_checks.font_families()`) plus any families declared
/// in this manifest's own `contributes.fontCatalogs`.
fn available_font_families(
    m: &Manifest,
    files: &dyn PackageFiles,
    ctx: &ValidateCtx,
) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = ctx.content_checks.font_families().into_iter().collect();
    for cat in &m.contributes.font_catalogs {
        let Some(bytes) = files.read(&cat.file) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        for entry in v
            .get("entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(fam) = entry.get("family").and_then(Value::as_str) {
                set.insert(fam.to_string());
            }
            for style in entry
                .get("styles")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                for face in style
                    .get("file")
                    .and_then(|f| f.get("faces"))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(fam) = face.get("family").and_then(Value::as_str) {
                        set.insert(fam.to_string());
                    }
                }
            }
        }
    }
    set
}

fn escape_pointer(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}
