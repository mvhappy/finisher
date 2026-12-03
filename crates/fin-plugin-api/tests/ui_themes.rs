//! Theme tokens, the locked set, CSS/URL rejection, font catalog checks, base fallback, WCAG AA
//! contrast lint, and the `ui.theme` class-V key consumer (plan 8K Task 4; first-class spec §4.3,
//! §5.6, §5.16, §9).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::customise::{PrecedenceClass, check_value, kernel_key};
use fin_plugin_api::features::{Feature, PREVIEW};
use fin_plugin_api::manifest::ui::themes::{
    InstalledTheme, ThemeBase, ThemeContribution, ThemeFallbackReason, resolve_theme_tokens,
    resolve_ui_theme,
};
use fin_plugin_api::manifest::ui::tokens::{
    BUILTIN_FONT_FAMILIES, LOCKED_TOKENS, LockedCategory, TOKEN_ROLES, TokenCategory, TokenKind,
    TokenValue, base_tokens, check_token_value, is_locked_token, token_role,
};
use fin_plugin_api::validate::ui::contrast::{
    AA_LARGE_OR_UI, AA_NORMAL_TEXT, LowContrastWarning, check_theme, contrast_ratio,
    relative_luminance, theme_warnings,
};
use fin_plugin_api::{
    ContentChecks, ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx_with, fixture, set};

struct ExtraFontChecks {
    families: Vec<String>,
}

impl ContentChecks for ExtraFontChecks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        fin_plugin_api::StructuralChecks.font_catalog(bytes)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        fin_plugin_api::StructuralChecks.caption_style(bytes)
    }

    fn font_families(&self) -> Vec<String> {
        let mut all = fin_plugin_api::StructuralChecks.font_families();
        all.extend(self.families.iter().cloned());
        all
    }
}

fn consuming_themes(checks: &dyn ContentChecks) -> ValidateCtx<'_> {
    let mut c = ctx_with(SourceClass::Registry, checks);
    c.features
        .insert(Feature::Kind(ContributionKind::UiThemes).id());
    c
}

fn theme_pack(themes: Value) -> Value {
    let mut v = fixture("content-pack");
    v = set(v, "/contributes/ui", json!({ "themes": themes }));
    v = set(v, "/preview", json!(["ui.themes"]));
    v = set(
        v,
        "/requires",
        json!([
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:ui.themes",
            PREVIEW.id().as_str()
        ]),
    );
    v
}

fn files_with_en(extra_en: Value, catalog: Option<Value>) -> MemFiles {
    let mut en = json!({
        "style.boldPop": "Bold pop",
        "model.tiny": "Finds things",
        "theme.midnight": "Midnight",
        "theme.daylight": "Daylight",
    });
    if let (Some(dst), Some(src)) = (en.as_object_mut(), extra_en.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    let mut f = MemFiles::full().with("i18n/en.json", en.to_string().as_bytes());
    if let Some(cat) = catalog {
        f = f.with("fonts/catalog.json", cat.to_string().as_bytes());
    }
    f
}

fn validate_themes(themes: Value) -> Result<Manifest, Vec<Invalid>> {
    let v = theme_pack(themes);
    let c = consuming_themes(&fin_plugin_api::StructuralChecks);
    check_with(&v, &files_with_en(json!({}), None), &c)
}

#[test]
fn token_table_closed() {
    // Seed roles cover all five categories fc §5.6 names: colour, typography, radius, density,
    // motion. Names are unique and kebab-case (valid `--fin-<role>` custom property suffixes).
    let mut names = BTreeSet::new();
    let mut categories = BTreeSet::new();
    for role in TOKEN_ROLES {
        assert!(
            names.insert(role.name),
            "duplicate token role {}",
            role.name
        );
        assert!(
            !role.name.is_empty()
                && role
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "role {:?} is not a CSS custom property suffix",
            role.name
        );
        assert_eq!(token_role(role.name), Some(role));
        categories.insert(role.category);
    }
    for cat in [
        TokenCategory::Color,
        TokenCategory::Typography,
        TokenCategory::Radius,
        TokenCategory::Density,
        TokenCategory::Motion,
    ] {
        assert!(categories.contains(&cat), "missing token category {cat:?}");
    }
    assert!(TOKEN_ROLES.iter().any(|r| r.kind == TokenKind::FontFamily));
    assert!(TOKEN_ROLES.iter().any(|r| r.kind == TokenKind::Color));

    // A valid theme using roles from the table passes.
    let ok = json!([{
        "name": "midnight",
        "title": "theme.midnight",
        "base": "dark",
        "tokens": {
            "bg-canvas": "#101216",
            "fg-primary": "#f5f7fa",
            "font-ui": "Inter",
            "font-size-md": 14,
            "radius-md": 6,
            "density-scale": 1.0,
            "motion-duration-fast-ms": 100,
            "motion-reduced": false
        }
    }]);
    validate_themes(ok).expect("valid theme passes");

    // An unknown token role (e.g. a Tailwind variable name or invented key) is refused.
    let bad = json!([{
        "name": "midnight",
        "base": "dark",
        "tokens": { "bg-slate-950": "#020617" }
    }]);
    let errs = validate_themes(bad).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("tokenUnknown"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/ui/themes/0/tokens/bg-slate-950")
    );
    assert_eq!(errs[0].details["token"], json!("bg-slate-950"));
}

#[test]
fn locked_tokens_unthemeable() {
    // All four locked categories (fc §5.6, §5.16): trust dialogs, attribution chrome, destructive
    // actions, focus rings. Locked tokens are disjoint from themeable roles and never appear in
    // base theme token maps.
    let locked_categories: BTreeSet<LockedCategory> =
        LOCKED_TOKENS.iter().map(|t| t.category).collect();
    for cat in [
        LockedCategory::TrustDialog,
        LockedCategory::AttributionChrome,
        LockedCategory::Destructive,
        LockedCategory::FocusRing,
    ] {
        assert!(
            locked_categories.contains(&cat),
            "missing locked category {cat:?}"
        );
    }
    for locked in LOCKED_TOKENS {
        assert!(is_locked_token(locked.name));
        assert!(
            token_role(locked.name).is_none(),
            "locked token {} must not be in TOKEN_ROLES",
            locked.name
        );
        assert!(!base_tokens(ThemeBase::Dark).contains_key(locked.name));
        assert!(!base_tokens(ThemeBase::Light).contains_key(locked.name));
    }

    // Attempting to override any locked token is refused with `tokenLocked`.
    for locked in LOCKED_TOKENS {
        let bad = json!([{
            "name": "spoof",
            "base": "dark",
            "tokens": { locked.name: "#00ff00" }
        }]);
        let errs = validate_themes(bad).unwrap_err();
        assert_eq!(errs.len(), 1, "{}: {errs:?}", locked.name);
        assert_eq!(errs[0].reason(), Some("tokenLocked"), "{}", locked.name);
        assert_eq!(
            errs[0].path(),
            Some(format!("/contributes/ui/themes/0/tokens/{}", locked.name).as_str())
        );
        assert_eq!(errs[0].details["token"], json!(locked.name));
    }
}

#[test]
fn no_css_url_or_font_url() {
    // CSS syntax, selectors, `url(...)`, `var(...)`, `@import`, `@font-face`, and font URLs are
    // refused everywhere in theme tokens (fc §5.6).
    let css_color_attacks = [
        "url(https://evil.example/a.png)",
        "var(--fin-focus-ring)",
        "calc(100% - 10px)",
        "#111111; background: url(https://evil.example/x)",
        "@import url(https://evil.example/x.css)",
        "https://evil.example/theme.css",
        "data:text/css,body{}",
        "body { color: red; }",
    ];
    for attack in css_color_attacks {
        let bad = json!([{
            "name": "bad-css",
            "base": "dark",
            "tokens": { "bg-canvas": attack }
        }]);
        let errs = validate_themes(bad).unwrap_err();
        assert_eq!(
            errs[0].reason(),
            Some("tokenCssOrUrl"),
            "attack {attack:?}: {errs:?}"
        );
    }

    let font_url_attacks = [
        "https://fonts.example/inter.woff2",
        "http://fonts.example/inter.ttf",
        "url(https://fonts.example/inter.woff2)",
        "data:font/woff2;base64,AAAA",
        "file:///usr/share/fonts/a.ttf",
        "@font-face { font-family: x; }",
        "Inter; color: red",
    ];
    for attack in font_url_attacks {
        let bad = json!([{
            "name": "bad-font-url",
            "base": "dark",
            "tokens": { "font-ui": attack }
        }]);
        let errs = validate_themes(bad).unwrap_err();
        assert_eq!(
            errs[0].reason(),
            Some("tokenCssOrUrl"),
            "font attack {attack:?}: {errs:?}"
        );
    }

    // Non-hex colour strings (e.g. CSS named colours or `rgb(...)`) and wrong value types are
    // refused as `tokenValue`.
    for bad_color in ["red", "rgb(10, 20, 30)", "#123", "#zzzzzz", ""] {
        let bad = json!([{
            "name": "bad-color",
            "base": "dark",
            "tokens": { "bg-canvas": bad_color }
        }]);
        let errs = validate_themes(bad).unwrap_err();
        assert_eq!(
            errs[0].reason(),
            Some("tokenValue"),
            "color {bad_color:?}: {errs:?}"
        );
    }

    // Extra top-level CSS fields on a theme object are refused by `deny_unknown_fields`.
    let with_css_field = json!([{
        "name": "bad-css-key",
        "base": "dark",
        "css": "body { color: red; }",
        "tokens": {}
    }]);
    let errs = validate_themes(with_css_field).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"), "{errs:?}");

    // Font family must exist in an installed catalog (built-in or installed packs) or in a font
    // catalog declared by this manifest.
    let unknown_font = json!([{
        "name": "unlisted-font",
        "base": "dark",
        "tokens": { "font-ui": "Unlisted Display" }
    }]);
    let errs = validate_themes(unknown_font.clone()).unwrap_err();
    assert_eq!(errs[0].reason(), Some("fontFamilyUnknown"), "{errs:?}");
    assert_eq!(errs[0].details["family"], json!("Unlisted Display"));

    // Declared in this manifest's `fontCatalogs`: passes.
    let declared_catalog = json!({
        "entries": [{ "id": "unlisted-display", "family": "Unlisted Display", "styles": [] }]
    });
    let v = theme_pack(unknown_font.clone());
    let c = consuming_themes(&fin_plugin_api::StructuralChecks);
    check_with(&v, &files_with_en(json!({}), Some(declared_catalog)), &c)
        .expect("font declared in manifest's fontCatalogs is accepted");

    // Provided by an installed font catalog via `ContentChecks::font_families`: passes.
    let extra = ExtraFontChecks {
        families: vec!["Unlisted Display".into()],
    };
    let c = consuming_themes(&extra);
    check_with(&v, &files_with_en(json!({}), None), &c)
        .expect("font from installed catalog is accepted");
}

#[test]
fn missing_tokens_fall_back_to_base() {
    // Both built-in base palettes define every themeable role, contain no locked tokens, and
    // pass WCAG AA themselves.
    for base in [ThemeBase::Dark, ThemeBase::Light] {
        let map = base_tokens(base);
        assert_eq!(map.len(), TOKEN_ROLES.len(), "{base:?}");
        for role in TOKEN_ROLES {
            assert!(
                map.contains_key(role.name),
                "{base:?} missing {}",
                role.name
            );
        }
        let empty_theme = ThemeContribution {
            name: "empty".into(),
            title: None,
            base,
            tokens: Default::default(),
        };
        let issues = fin_plugin_api::validate::ui::contrast::check_theme(&empty_theme);
        assert!(
            issues.is_empty(),
            "base theme {base:?} must pass WCAG AA: {issues:?}"
        );
    }

    // A theme overriding only one token gets all remaining tokens from its base.
    let mut partial = ThemeContribution {
        name: "warm-dark".into(),
        title: None,
        base: ThemeBase::Dark,
        tokens: Default::default(),
    };
    partial.tokens.insert(
        "accent-primary".into(),
        TokenValue::String("#e07a5f".into()),
    );
    let resolved = resolve_theme_tokens(&partial);
    assert_eq!(resolved.len(), TOKEN_ROLES.len());
    assert_eq!(
        resolved.get("accent-primary"),
        Some(&TokenValue::String("#e07a5f".into()))
    );
    assert_eq!(
        resolved.get("bg-canvas"),
        base_tokens(ThemeBase::Dark).get("bg-canvas")
    );
    assert_eq!(
        resolved.get("fg-primary"),
        base_tokens(ThemeBase::Dark).get("fg-primary")
    );

    // Same for a light base.
    partial.base = ThemeBase::Light;
    let resolved_light = resolve_theme_tokens(&partial);
    assert_eq!(
        resolved_light.get("bg-canvas"),
        base_tokens(ThemeBase::Light).get("bg-canvas")
    );
}

#[test]
fn contrast_below_aa_warns_low_contrast() {
    // WCAG 2.x luminance and ratio sanity checks.
    assert!((relative_luminance([0, 0, 0]) - 0.0).abs() < 1e-9);
    assert!((relative_luminance([255, 255, 255]) - 1.0).abs() < 1e-9);
    assert!((contrast_ratio([0, 0, 0, 255], [255, 255, 255, 255], [0, 0, 0]) - 21.0).abs() < 1e-6);
    assert!(
        contrast_ratio([0x76, 0x76, 0x76, 255], [255, 255, 255, 255], [0, 0, 0]) >= AA_NORMAL_TEXT
    );
    assert!(
        contrast_ratio([0x77, 0x77, 0x77, 255], [255, 255, 255, 255], [0, 0, 0]) < AA_NORMAL_TEXT
    );
    assert_eq!(AA_NORMAL_TEXT, 4.5);
    assert_eq!(AA_LARGE_OR_UI, 3.0);

    // A theme with low-contrast text is STILL valid (contrast is a plan warning, fc §5.6), and
    // `theme_warnings` emits `lowContrast {theme, roles, pairs}`.
    let low_text = json!([{
        "name": "murky",
        "base": "dark",
        "tokens": {
            "bg-surface": "#181b22",
            "fg-primary": "#333845"
        }
    }]);
    let manifest = validate_themes(low_text).expect("low contrast is a warning, not a refusal");
    let warnings = theme_warnings(&manifest);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].code, "lowContrast");
    assert_eq!(warnings[0].theme, "murky");
    assert!(warnings[0].roles.contains(&"fg-primary".to_string()));
    assert!(
        warnings[0].pairs.iter().any(|p| p.role == "fg-primary"
            && p.against == "bg-surface"
            && p.required == 4.5
            && p.ratio < 4.5),
        "{:?}",
        warnings[0].pairs
    );

    // Large text (`fg-heading`) and UI roles (`accent-primary`, `border-default`) use 3.0:1:
    // a colour at ~3.5:1 against `#ffffff` (`#808080` is 3.95:1) passes large/UI (3.0) while
    // failing normal text (4.5).
    let mid_gray = "#808080";
    let r = contrast_ratio([0x80, 0x80, 0x80, 255], [0xff, 0xff, 0xff, 255], [0, 0, 0]);
    assert!((3.0..4.5).contains(&r), "expected 3.0 <= {r} < 4.5");
    let ui_ok_text_bad = json!([{
        "name": "split-aa",
        "base": "light",
        "tokens": {
            "fg-heading": mid_gray,
            "border-default": mid_gray,
            "fg-muted": mid_gray
        }
    }]);
    let m = validate_themes(ui_ok_text_bad).unwrap();
    let w = theme_warnings(&m);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].roles, vec!["fg-muted"]);

    // Overriding `bg-surface` to white on a dark base makes fallback `fg-primary` fail contrast.
    let mismatched_base = json!([{
        "name": "wrong-base",
        "base": "dark",
        "tokens": { "bg-surface": "#ffffff" }
    }]);
    let m = validate_themes(mismatched_base).unwrap();
    let w = theme_warnings(&m);
    assert_eq!(w.len(), 1);
    assert!(w[0].roles.contains(&"fg-primary".to_string()));
}

#[test]
fn resolve_ui_theme_picks_installed_ref_or_falls_back() {
    // The helper under `select_ui` (`tests/ui_selection.rs`); the plan's
    // `ui_theme_key_resolves_theme_ref` drives a project's value through the layers to it in
    // `apps/finisherd/test/ui-appearance.test.ts`.
    // 8I Task 1's kernel key row for `ui.theme`: class V, project-settable, ref of `theme`.
    let key = kernel_key("ui.theme").expect("ui.theme is in KERNEL_KEYS");
    assert_eq!(key.class, PrecedenceClass::V);
    assert!(key.project_settable);
    assert!(!key.guarded);
    assert!(check_value("ui.theme", &json!("@acme/brand:midnight")).is_ok());

    let mut custom = ThemeContribution {
        name: "midnight".into(),
        title: None,
        base: ThemeBase::Dark,
        tokens: Default::default(),
    };
    custom
        .tokens
        .insert("bg-canvas".into(), TokenValue::String("#050608".into()));
    let installed = [InstalledTheme {
        id: "@acme/brand:midnight".into(),
        theme: &custom,
    }];

    // A `ui.theme` ref naming an installed theme selects it and resolves missing tokens from its
    // base.
    let picked = resolve_ui_theme(
        Some(&json!("@acme/brand:midnight")),
        &installed,
        ThemeBase::Light,
    );
    assert_eq!(picked.selected.as_deref(), Some("@acme/brand:midnight"));
    assert_eq!(picked.requested.as_deref(), Some("@acme/brand:midnight"));
    assert_eq!(picked.base, ThemeBase::Dark);
    assert_eq!(picked.fallback, None);
    assert_eq!(
        picked.tokens.get("bg-canvas"),
        Some(&TokenValue::String("#050608".into()))
    );
    assert_eq!(
        picked.tokens.get("fg-primary"),
        base_tokens(ThemeBase::Dark).get("fg-primary")
    );

    // An unknown ref falls back to the base theme and says so.
    let missing = resolve_ui_theme(
        Some(&json!("@acme/brand:gone")),
        &installed,
        ThemeBase::Dark,
    );
    assert_eq!(missing.selected, None);
    assert_eq!(missing.requested.as_deref(), Some("@acme/brand:gone"));
    assert_eq!(missing.base, ThemeBase::Dark);
    assert_eq!(missing.fallback, Some(ThemeFallbackReason::UnknownRef));
    assert_eq!(missing.tokens, base_tokens(ThemeBase::Dark));

    // Unset (`None` or `null`) and malformed values fall back with their reasons.
    let unset = resolve_ui_theme(None, &installed, ThemeBase::Light);
    assert_eq!(unset.fallback, Some(ThemeFallbackReason::Unset));
    assert_eq!(unset.base, ThemeBase::Light);
    let invalid = resolve_ui_theme(Some(&json!(42)), &installed, ThemeBase::Dark);
    assert_eq!(invalid.fallback, Some(ThemeFallbackReason::InvalidRef));
}

#[test]
fn theme_names_and_title_keys_checked() {
    // Duplicate theme name refused.
    let dup = json!([
        { "name": "midnight", "base": "dark", "tokens": {} },
        { "name": "midnight", "base": "light", "tokens": {} }
    ]);
    let errs = validate_themes(dup).unwrap_err();
    assert_eq!(errs[0].reason(), Some("duplicateTheme"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/themes/1/name"));

    // Invalid theme name refused.
    let bad_name = json!([{ "name": "Bad Theme", "base": "dark", "tokens": {} }]);
    let errs = validate_themes(bad_name).unwrap_err();
    assert_eq!(errs[0].reason(), Some("themeName"));

    // Missing message key on `title` refused by `validate::messages`.
    let missing_title = json!([{
        "name": "midnight",
        "title": "theme.missing",
        "base": "dark",
        "tokens": {}
    }]);
    let errs = validate_themes(missing_title).unwrap_err();
    assert_eq!(errs[0].reason(), Some("messageKeyMissing"));
    assert_eq!(errs[0].path(), Some("/contributes/ui/themes/0/title"));
}

#[test]
fn translucent_background_composited_over_canvas() {
    // Translucent light tint over dark canvas (`#ffffff14` over `#111318` composites to `#24262a`)
    // keeps high contrast with `fg-primary` (`#f0f2f7`): no false `lowContrast` warning.
    let dark_tint = json!([{
        "name": "dark-tint",
        "base": "dark",
        "tokens": { "bg-selected": "#ffffff14" }
    }]);
    let m = validate_themes(dark_tint).expect("translucent bg-selected is valid");
    assert!(
        theme_warnings(&m).is_empty(),
        "translucent light bg over dark canvas should not trigger false lowContrast: {:?}",
        theme_warnings(&m)
    );

    // Translucent dark tint over light canvas (`#00000014` over `#f7f8fa` composites to light gray)
    // keeps high contrast with dark `fg-primary` (`#12151c`): no false `lowContrast` warning.
    let light_tint = json!([{
        "name": "light-tint",
        "base": "light",
        "tokens": { "bg-selected": "#00000014" }
    }]);
    let m = validate_themes(light_tint).expect("translucent dark bg-selected is valid");
    assert!(
        theme_warnings(&m).is_empty(),
        "translucent dark bg over light canvas should not trigger false lowContrast: {:?}",
        theme_warnings(&m)
    );

    // Conversely, a translucent dark surface over a light canvas paired with white text fails
    // contrast once composited over `bg-canvas` (scoring it as opaque `#000000` would miss this).
    let light_with_translucent_dark = json!([{
        "name": "washed-out",
        "base": "light",
        "tokens": {
            "bg-surface": "#00000020",
            "fg-primary": "#ffffff"
        }
    }]);
    let m = validate_themes(light_with_translucent_dark).unwrap();
    let w = theme_warnings(&m);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].pairs
            .iter()
            .any(|p| p.role == "fg-primary" && p.against == "bg-surface" && p.ratio < 4.5),
        "{:?}",
        w[0].pairs
    );

    // Translucent `bg-canvas` itself composites over the base theme's opaque `bg-canvas`.
    let translucent_canvas = json!([{
        "name": "glass-dark",
        "base": "dark",
        "tokens": { "bg-canvas": "#ffffff14" }
    }]);
    let m = validate_themes(translucent_canvas).unwrap();
    assert!(
        theme_warnings(&m).is_empty(),
        "translucent bg-canvas should composite over base bg-canvas: {:?}",
        theme_warnings(&m)
    );
}

#[test]
fn failing_ratio_never_rounds_up_to_required_and_warning_round_trips() {
    // `#767776` on `#ffffff` has true contrast ratio ~4.49617 (< 4.5); reported ratio must stay
    // strictly below `required` (never rounded up to 4.5).
    let mut theme = ThemeContribution {
        name: "borderline".into(),
        title: None,
        base: ThemeBase::Light,
        tokens: Default::default(),
    };
    theme
        .tokens
        .insert("fg-muted".into(), TokenValue::String("#767776".into()));
    let issues = check_theme(&theme);
    let issue = issues
        .iter()
        .find(|i| i.role == "fg-muted" && i.against == "bg-surface")
        .expect("borderline #767776 on #ffffff fails AA 4.5:1");
    assert!(
        issue.ratio < issue.required,
        "failing ratio {} must stay strictly below required {}",
        issue.ratio,
        issue.required
    );

    // `LowContrastWarning` must round-trip through owned JSON deserialization.
    let manifest = validate_themes(json!([{
        "name": "borderline",
        "base": "light",
        "tokens": { "fg-muted": "#767776" }
    }]))
    .unwrap();
    let warnings = theme_warnings(&manifest);
    assert_eq!(warnings.len(), 1);
    let encoded = serde_json::to_string(&warnings[0]).unwrap();
    let decoded: LowContrastWarning = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, warnings[0]);
}

#[test]
fn contrast_keeps_fractional_channels_at_the_aa_boundary() {
    // `#0800288b` over opaque white composites to (120.36, 116.0, 137.80) in sRGB: 4.4989:1,
    // below AA 4.5. Rounding each composited channel to 8 bits first, (120, 116, 138), scores
    // 4.5028:1 and would let the failing pair through, so channels stay fractional all the way
    // through relative luminance.
    let r = contrast_ratio(
        [0x08, 0x00, 0x28, 0x8b],
        [0xff, 0xff, 0xff, 0xff],
        [0, 0, 0],
    );
    assert!(
        (r - 4.498_907).abs() < 1e-5,
        "unrounded composite is 4.4989:1, got {r}"
    );
    assert!(r < AA_NORMAL_TEXT, "{r} must fail AA 4.5:1");

    // The same pair on a theme: `fg-primary` against an opaque white `bg-canvas` warns.
    let mut theme = ThemeContribution {
        name: "edge".into(),
        title: None,
        base: ThemeBase::Light,
        tokens: Default::default(),
    };
    theme
        .tokens
        .insert("bg-canvas".into(), TokenValue::String("#ffffff".into()));
    theme
        .tokens
        .insert("fg-primary".into(), TokenValue::String("#0800288b".into()));
    let issues = check_theme(&theme);
    let issue = issues
        .iter()
        .find(|i| i.role == "fg-primary" && i.against == "bg-canvas")
        .unwrap_or_else(|| panic!("#0800288b over #ffffff fails AA 4.5:1: {issues:?}"));
    assert_eq!(issue.ratio, 4.49);
    assert_eq!(issue.required, AA_NORMAL_TEXT);

    // Neighbours keep their verdicts: one alpha step more opaque passes, one less still fails.
    let opaque_step = contrast_ratio([0x08, 0x00, 0x28, 0x8c], [0xff; 4], [0, 0, 0]);
    assert!(opaque_step >= AA_NORMAL_TEXT, "{opaque_step}");
    let clear_step = contrast_ratio([0x08, 0x00, 0x28, 0x8a], [0xff; 4], [0, 0, 0]);
    assert!(clear_step < AA_NORMAL_TEXT, "{clear_step}");
}

#[test]
fn font_family_limit_counts_characters() {
    // The limit is 128 characters (fc §5.6), not 128 UTF-8 bytes: a 128-character family of
    // two-byte characters (256 bytes) is a well-formed value, and 129 characters is not.
    let role = token_role("font-ui").expect("font-ui is a token role");
    let at_limit = "é".repeat(128);
    assert_eq!(at_limit.len(), 256);
    assert!(check_token_value(role, &TokenValue::String(at_limit)).is_ok());
    let over = "é".repeat(129);
    assert!(check_token_value(role, &TokenValue::String(over)).is_err());
    let ascii_over = "a".repeat(129);
    assert!(check_token_value(role, &TokenValue::String(ascii_over)).is_err());
    assert!(check_token_value(role, &TokenValue::String("a".repeat(128))).is_ok());
}

#[test]
fn builtin_font_families_matches_catalog_json() {
    let catalog: Value = serde_json::from_str(include_str!("../../fin-fonts/catalog/catalog.json"))
        .expect("builtin catalog.json parses");
    let mut seen = BTreeSet::new();
    let mut expected = Vec::new();
    for entry in catalog["entries"].as_array().unwrap() {
        let fam = entry["family"].as_str().unwrap();
        if seen.insert(fam) {
            expected.push(fam);
        }
        for style in entry["styles"].as_array().unwrap() {
            for face in style["file"]["faces"].as_array().unwrap() {
                let face_fam = face["family"].as_str().unwrap();
                if seen.insert(face_fam) {
                    expected.push(face_fam);
                }
            }
        }
    }
    assert_eq!(BUILTIN_FONT_FAMILIES, expected.as_slice());
}
