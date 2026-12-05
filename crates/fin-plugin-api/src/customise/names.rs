//! Names in the customisation model (first-class spec §4.3, §4.4): key names, the alias kinds and
//! their flags, the closed capability list of `defaults.provider.<capability>`, and `ref` values,
//! which are qualified ids or a kernel or bundled bare name and never a path.

use std::fmt;

use schemars::JsonSchema;
use serde::Serialize;

use crate::content_ref::{ContentRef, is_content_name};

/// A key name: `[a-z][A-Za-z0-9]*(\.[a-z][A-Za-z0-9:-]*)+`, for kernel keys and plugin `settings`
/// keys alike. [`is_key_name`] is its matcher; the TypeScript mirror exports this pattern.
pub const KEY_NAME_REGEX: &str = r"^[a-z][A-Za-z0-9]*(\.[a-z][A-Za-z0-9:-]*)+$";

/// Whether `s` matches [`KEY_NAME_REGEX`].
pub fn is_key_name(s: &str) -> bool {
    let mut segments = s.split('.');
    let first = segments.next().unwrap_or_default();
    let head = |seg: &str| seg.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
    if !head(first) || !first.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let mut rest = 0;
    for seg in segments {
        rest += 1;
        let ok = |c: u8| c.is_ascii_alphanumeric() || c == b':' || c == b'-';
        if !head(seg) || !seg.bytes().all(ok) {
            return false;
        }
    }
    rest > 0
}

/// A short name an alias gives (`names.<kind>.<short>`): a content name, `[a-z0-9][a-z0-9-]{0,63}`.
pub fn is_short_name(s: &str) -> bool {
    is_content_name(s)
}

/// The kinds of named definitions an alias may point at (`names.<kind>.<short>`, §4.3). Each
/// carries the flags of its kind: aliases of kinds that steer an agent, cost money or authorise
/// (roles, prompts, skills, rubrics, QA profiles, keymaps, providers, profiles) are guarded and
/// never project-settable; the presentation kinds are project-settable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AliasKind {
    CaptionStyle,
    FormatTemplate,
    ExportPreset,
    EditPreset,
    Theme,
    Layout,
    Role,
    Prompt,
    Skill,
    Rubric,
    QaProfile,
    Keymap,
    Provider,
    Profile,
}

impl AliasKind {
    /// Every kind, the project-settable ones first.
    pub const ALL: [AliasKind; 14] = [
        AliasKind::CaptionStyle,
        AliasKind::FormatTemplate,
        AliasKind::ExportPreset,
        AliasKind::EditPreset,
        AliasKind::Theme,
        AliasKind::Layout,
        AliasKind::Role,
        AliasKind::Prompt,
        AliasKind::Skill,
        AliasKind::Rubric,
        AliasKind::QaProfile,
        AliasKind::Keymap,
        AliasKind::Provider,
        AliasKind::Profile,
    ];

    /// Its wire name, as in `names.<kind>`.
    pub fn name(self) -> &'static str {
        match self {
            AliasKind::CaptionStyle => "captionStyle",
            AliasKind::FormatTemplate => "formatTemplate",
            AliasKind::ExportPreset => "exportPreset",
            AliasKind::EditPreset => "editPreset",
            AliasKind::Theme => "theme",
            AliasKind::Layout => "layout",
            AliasKind::Role => "role",
            AliasKind::Prompt => "prompt",
            AliasKind::Skill => "skill",
            AliasKind::Rubric => "rubric",
            AliasKind::QaProfile => "qaProfile",
            AliasKind::Keymap => "keymap",
            AliasKind::Provider => "provider",
            AliasKind::Profile => "profile",
        }
    }

    /// Whether a trusted project file may alias this kind (§4.3: "an alias takes the flag of its kind").
    pub fn project_settable(self) -> bool {
        matches!(
            self,
            AliasKind::CaptionStyle
                | AliasKind::FormatTemplate
                | AliasKind::ExportPreset
                | AliasKind::EditPreset
                | AliasKind::Theme
                | AliasKind::Layout
        )
    }

    /// Whether its aliases are guarded (§4.3): watched for edits outside `customise.set` (§4.2)
    /// and pinned where §4.7 says. Exactly the kinds that are not project-settable.
    pub fn guarded(self) -> bool {
        !self.project_settable()
    }

    /// Whether a non-human caller of `customise.names` sees definitions of this kind (§4.8): the
    /// kinds an agent can use in a command. Effects and LUTs are reached by kind or qualified id
    /// and have no aliases.
    pub fn agent_visible(self) -> bool {
        matches!(
            self,
            AliasKind::CaptionStyle
                | AliasKind::FormatTemplate
                | AliasKind::ExportPreset
                | AliasKind::EditPreset
        )
    }

    /// The kernel's own spelling of a bare name of this kind beside a plain content name, if it
    /// has one: built-in caption styles are `preset:<name>` (`fin_core::captions::PRESET_PREFIX`).
    fn kernel_prefix(self) -> Option<&'static str> {
        match self {
            AliasKind::CaptionStyle => Some(fin_core::captions::PRESET_PREFIX),
            _ => None,
        }
    }

    /// Its row in the export.
    pub fn row(self) -> AliasKindRow {
        AliasKindRow {
            kind: self,
            project_settable: self.project_settable(),
            agent_visible: self.agent_visible(),
            guarded: self.guarded(),
        }
    }
}

/// The kind a `names.<kind>` key names, if any.
pub fn alias_kind(name: &str) -> Option<AliasKind> {
    AliasKind::ALL.into_iter().find(|k| k.name() == name)
}

/// One alias kind as the TypeScript mirror and the reference page list it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AliasKindRow {
    pub kind: AliasKind,
    pub project_settable: bool,
    pub agent_visible: bool,
    pub guarded: bool,
}

/// A generation modality (sub-project 8 spec §9.1's `providers[].modalities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Modality {
    Image,
    Video,
    Voice,
    Music,
    Sfx,
    Dubbing,
}

impl Modality {
    pub const ALL: [Modality; 6] = [
        Modality::Image,
        Modality::Video,
        Modality::Voice,
        Modality::Music,
        Modality::Sfx,
        Modality::Dubbing,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Modality::Image => "image",
            Modality::Video => "video",
            Modality::Voice => "voice",
            Modality::Music => "music",
            Modality::Sfx => "sfx",
            Modality::Dubbing => "dubbing",
        }
    }

    pub fn parse(s: &str) -> Option<Modality> {
        Modality::ALL.into_iter().find(|m| m.name() == s)
    }
}

/// A capability with several possible providers (§4.5), the `<capability>` of
/// `defaults.provider.<capability>`. Closed: [`CAPABILITY_PATTERNS`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// `transcribe:<language>`: a BCP 47 primary language subtag in lower case, 2 to 8 letters
    /// (RFC 5646 §2.1, as `fin_core::analysis::language` reads it).
    Transcribe(String),
    /// `matte`: the matte producer.
    Matte,
    /// `generate:<modality>`: the default generation model; its value is `{provider, model}`.
    Generate(Modality),
}

impl Capability {
    pub fn parse(s: &str) -> Option<Capability> {
        if s == "matte" {
            return Some(Capability::Matte);
        }
        if let Some(lang) = s.strip_prefix("transcribe:") {
            let ok = (2..=8).contains(&lang.len()) && lang.bytes().all(|c| c.is_ascii_lowercase());
            return ok.then(|| Capability::Transcribe(lang.to_string()));
        }
        s.strip_prefix("generate:")
            .and_then(Modality::parse)
            .map(Capability::Generate)
    }

    /// Whether a provider for it is named with a model (`{provider, model}`), not by a ref alone.
    pub fn takes_model(&self) -> bool {
        matches!(self, Capability::Generate(_))
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Capability::Transcribe(lang) => write!(f, "transcribe:{lang}"),
            Capability::Matte => f.write_str("matte"),
            Capability::Generate(m) => write!(f, "generate:{}", m.name()),
        }
    }
}

/// One entry of the closed capability list: its spec spelling and the pattern [`Capability::parse`]
/// accepts, for the TypeScript mirror.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CapabilityPattern {
    pub pattern: &'static str,
    pub regex: &'static str,
}

/// The closed capability list (§4.5; 8I plan Task 1). The `generate` regex lists
/// [`Modality::ALL`] in order (a test pins it).
pub const CAPABILITY_PATTERNS: [CapabilityPattern; 3] = [
    CapabilityPattern {
        pattern: "transcribe:<bcp47 primary>",
        regex: "^transcribe:[a-z]{2,8}$",
    },
    CapabilityPattern {
        pattern: "matte",
        regex: "^matte$",
    },
    CapabilityPattern {
        pattern: "generate:<modality>",
        regex: "^generate:(image|video|voice|music|sfx|dubbing)$",
    },
];

/// Why a value is not what its key or alias takes. Task 4's error codes carry [`Self::reason`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueProblem {
    /// No kernel key of that name (a plugin key is checked by its `settings` contribution).
    KeyUnknown,
    /// An alias's short name is not a content name.
    ShortName,
    NotString,
    NotList,
    NotObject,
    /// A `{provider, model}` pair with a field missing or one it does not have.
    Field,
    /// A string that names a file, not a definition: no type admits a path.
    Path,
    /// Neither a qualified id nor a bare name of the kernel's or a bundled plugin's.
    NotRef,
    /// A list of refs names one twice.
    Duplicate,
    /// An empty model id.
    Model,
    /// An alias target, or a provider default, that is a bare name, not a qualified id (8I plan
    /// Decision 4; a provider: 8I Task 8).
    NotQualified,
    /// Not a well-formed language tag ([`is_language_tag`]).
    LanguageTag,
    /// An inline value nested deeper than its key allows.
    TooDeep,
}

impl ValueProblem {
    pub fn reason(self) -> &'static str {
        match self {
            ValueProblem::KeyUnknown => "keyUnknown",
            ValueProblem::ShortName => "shortName",
            ValueProblem::NotString => "notString",
            ValueProblem::NotList => "notList",
            ValueProblem::NotObject => "notObject",
            ValueProblem::Field => "field",
            ValueProblem::Path => "path",
            ValueProblem::NotRef => "notRef",
            ValueProblem::Duplicate => "duplicate",
            ValueProblem::Model => "model",
            ValueProblem::NotQualified => "notQualified",
            ValueProblem::LanguageTag => "languageTag",
            ValueProblem::TooDeep => "tooDeep",
        }
    }
}

/// Whether `s` reads as a file path or URL: a separator, a leading `.` or `~`, or a drive letter.
/// A string starting with `@` is a malformed qualified id instead.
fn looks_like_path(s: &str) -> bool {
    let b = s.as_bytes();
    !s.starts_with('@')
        && (s.contains('/')
            || s.contains('\\')
            || s.starts_with('.')
            || s.starts_with('~')
            || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'))
}

/// A `ref` of `kind`: a qualified id `@publisher/pack:name`, or a bare name (the kernel's or the
/// one bundled plugin's that defines it, §4.4 step 5), which for caption styles includes the
/// kernel's `preset:<name>`. Whether it resolves is the name resolver's question, not this one.
pub fn check_ref(kind: AliasKind, s: &str) -> Result<(), ValueProblem> {
    if ContentRef::parse(s).is_ok() || is_content_name(s) {
        return Ok(());
    }
    let kernel = kind
        .kernel_prefix()
        .and_then(|p| s.strip_prefix(p))
        .is_some_and(is_content_name);
    if kernel {
        Ok(())
    } else if looks_like_path(s) {
        Err(ValueProblem::Path)
    } else {
        Err(ValueProblem::NotRef)
    }
}

/// Whether `s` is a well-formed language tag: RFC 5646's `langtag` in any case (a language,
/// then an optional script, region, variants, extensions and private use, as in `pt-BR` or
/// `sr-Latn-RS`). Its form only, never a list of languages; a private-use-only tag (`x-...`)
/// and the grandfathered ones name no interface language and are refused.
pub fn is_language_tag(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let alnum = |p: &str, min: usize, max: usize| {
        (min..=max).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric())
    };
    let alpha = |p: &str, min: usize, max: usize| {
        (min..=max).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphabetic())
    };
    let digits = |p: &str| p.bytes().all(|c| c.is_ascii_digit());
    let at = |i: usize| parts.get(i).copied();
    let mut i = 1;
    // language: 2 or 3 letters with up to three extended subtags, or 4 to 8 letters.
    match parts[0] {
        p if alpha(p, 2, 3) => {
            let extended = i + 3;
            while i < extended && at(i).is_some_and(|p| alpha(p, 3, 3)) {
                i += 1;
            }
        }
        p if alpha(p, 4, 8) => {}
        _ => return false,
    }
    // script, then region.
    if at(i).is_some_and(|p| alpha(p, 4, 4)) {
        i += 1;
    }
    if at(i).is_some_and(|p| alpha(p, 2, 2) || (p.len() == 3 && digits(p))) {
        i += 1;
    }
    // variants: 5 to 8 characters, or 4 starting with a digit.
    while at(i).is_some_and(|p| alnum(p, 5, 8) || (alnum(p, 4, 4) && digits(&p[..1]))) {
        i += 1;
    }
    // extensions: a singleton other than `x`, then one or more subtags of 2 to 8.
    while at(i).is_some_and(|p| alnum(p, 1, 1) && !p.eq_ignore_ascii_case("x")) {
        i += 1;
        let first = i;
        while at(i).is_some_and(|p| alnum(p, 2, 8)) {
            i += 1;
        }
        if i == first {
            return false;
        }
    }
    // private use: `x`, then one or more subtags of 1 to 8.
    if at(i).is_some_and(|p| p.eq_ignore_ascii_case("x")) {
        i += 1;
        let first = i;
        while at(i).is_some_and(|p| alnum(p, 1, 8)) {
            i += 1;
        }
        if i == first {
            return false;
        }
    }
    i == parts.len()
}

/// A provider catalogue's model id (`openai/gpt-image-1`): any non-empty string. The catalogue
/// that declares it owns its spelling (plugins spec §9.1), so nothing more is checked here.
pub fn check_model_id(s: &str) -> Result<(), ValueProblem> {
    if s.is_empty() {
        Err(ValueProblem::Model)
    } else {
        Ok(())
    }
}

/// An alias target of `kind`: what [`check_ref`] takes, less a bare name, so an alias names a
/// definition directly (8I plan Decision 4). A caption style may name the kernel's own
/// `preset:<name>`, which is how the kernel qualifies its built-ins.
pub fn check_alias_target(kind: AliasKind, s: &str) -> Result<(), ValueProblem> {
    check_ref(kind, s)?;
    if is_content_name(s) {
        Err(ValueProblem::NotQualified)
    } else {
        Ok(())
    }
}
