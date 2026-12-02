//! The closed vocabulary of declarative surfaces (first-class spec §5.3, §5.13, §5.16, §5.17):
//! `section`, `row`, `text`, `list`, `field`, `button`, `progress`, `thumb`, `empty`, `meter`
//! and `drop`, with `view` reserved until 8H. An element is an object tagged by `type`; any other
//! `type` or field is a schema error. There is no free HTML, markdown, link or remote image:
//! text is a message key with bound parameters or a bound value typed as content, a link is a
//! `button` whose `url` is a fixed string, and a thumbnail names an asset or an artifact.
//!
//! Values are bound ([`Bind`]) from the surface's state document (`{state: <pointer>}`), host
//! context (`{context: <path>}`), a live source (`{live: <source>}`, only in [`LIVE_ELEMENTS`])
//! or, inside a list's item template, the item (`{item: <pointer>}`). Validation is in
//! `validate::ui`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use super::expr::Expr;

/// The elements, in the spec's order.
pub const ELEMENTS: &[&str] = &[
    "section", "row", "text", "list", "field", "button", "progress", "thumb", "empty", "meter",
    "drop",
];

/// Element names reserved and refused until their batch (fc §5.17): `view` arrives with 8H.
pub const RESERVED_ELEMENTS: &[&str] = &["view"];

/// The elements that may bind a live source (fc §5.13).
pub const LIVE_ELEMENTS: &[&str] = &["text", "progress", "meter"];

/// A `field`'s kinds: the settings and argument schema subset's scalars (fc §5.3).
pub const FIELD_KINDS: &[&str] = &["bool", "int", "number", "string", "enum"];

/// Where a bound value comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Bind {
    /// A JSON pointer into the surface's state document.
    State(String),
    /// A host-context path.
    Context(String),
    /// A live source: drawn by the host, never sent to the plugin.
    Live(String),
    /// A JSON pointer into the current item of a list's item template.
    Item(String),
}

/// Text: a message key with bound parameters, or a bound value shown as plain text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Text {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<BTreeMap<String, Bind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Bind>,
}

/// One of the plugin's own commands, with arguments bound by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandCall {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<BTreeMap<String, Bind>>,
}

/// A `field`'s input, by kind. Every variant is a struct, `Bool {}` included: serde ignores the
/// extra keys of an internally tagged unit variant, which `deny_unknown_fields` refuses only on
/// a struct variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FieldInput {
    Bool {},
    Int {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<Number>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Number>,
    },
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<Number>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Number>,
    },
    String {
        #[serde(default, rename = "maxLength", skip_serializing_if = "Option::is_none")]
        max_length: Option<u32>,
    },
    Enum {
        values: Vec<String>,
    },
}

/// A pending argument of one of the plugin's commands, named by a JSON pointer into its `args`
/// schema (the plan's open point: nested arguments bind too).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArgTarget {
    pub command: String,
    pub pointer: String,
}

/// What a `field` edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FieldTarget {
    /// A param of the selection, by its path.
    Param(String),
    /// A slot path, `@<publisher>/<name>:<slot><pointer>`.
    Slot(String),
    /// One of the plugin's settings.
    Setting(String),
    /// A pending command argument.
    Arg(ArgTarget),
}

/// What a `drop` accepts: ids of these, never files or paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DropAccept {
    Asset,
    Item,
    Track,
    Mark,
}

/// A thumbnail's reference: a bound value, or a literal asset id or artifact reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ThumbRef {
    Bind(Bind),
    Literal(String),
}

/// One element of a declarative tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Element {
    Section {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<Text>,
        children: Vec<Element>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Row {
        children: Vec<Element>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Text {
        text: Text,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    List {
        items: Bind,
        item: Box<Element>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty: Option<Box<Element>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Field {
        label: String,
        input: FieldInput,
        bind: FieldTarget,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Button {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<CommandCall>,
        /// A fixed URL under one of the plugin's `net` origins, opened in the system browser.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Progress {
        value: Bind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Thumb {
        #[serde(rename = "ref")]
        reference: ThumbRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Empty {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<Text>,
    },
    Meter {
        value: Bind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    Drop {
        label: String,
        accept: Vec<DropAccept>,
        command: CommandCall,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Expr>,
    },
    /// Reserved (8H): parsed so validation can name it, then refused.
    #[schemars(skip)]
    View(Map<String, Value>),
}

impl Element {
    /// The element's `when`, if it has one.
    pub fn when(&self) -> Option<&Expr> {
        match self {
            Element::Section { when, .. }
            | Element::Row { when, .. }
            | Element::Text { when, .. }
            | Element::List { when, .. }
            | Element::Field { when, .. }
            | Element::Button { when, .. }
            | Element::Progress { when, .. }
            | Element::Thumb { when, .. }
            | Element::Meter { when, .. }
            | Element::Drop { when, .. } => when.as_ref(),
            Element::Empty { .. } | Element::View(_) => None,
        }
    }
}
