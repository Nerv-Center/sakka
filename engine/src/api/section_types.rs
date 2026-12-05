//! The shape of the section-type metadata the page, Portal and space editors
//! share. Static data; no handler lives here.

use serde::Serialize;

/// Available section types and their field schemas. Shared with the space
/// section-types catalog (api::spaces) — both editors consume one shape.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SectionTypeDef {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) fields: Vec<FieldDef>,
}

#[derive(Serialize, Default, schemars::JsonSchema)]
pub struct FieldDef {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) field_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) default: Option<serde_json::Value>,
    // `#[schemars(default)]` marks the field not-required in the generated
    // schema, matching the wire: schemars only reads `Option<T>` as a signal
    // of optionality by default, so a non-Option field with
    // `skip_serializing_if` (this one, and `collapsible` below) would
    // otherwise stay in the schema's `required` list even though the key is
    // genuinely omitted whenever it's empty/false — Value.Check would then
    // reject the majority of real catalog entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(default)]
    pub(crate) options: Vec<&'static str>,
    /// Purpose group the editor renders this field under (e.g. "Content",
    /// "Band", "Mascot"). Ungrouped fields render flat, as before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) group: Option<&'static str>,
    /// Render hint for enum fields: "segmented" shows the options as a
    /// segmented control instead of a dropdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) control: Option<&'static str>,
    /// One-line helper the editor shows under the control.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hint: Option<&'static str>,
    /// Only show this field while another field holds a given value
    /// (e.g. scroll distance only while "pin while scrolling" is on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) show_when: Option<ShowWhen>,
    /// This field's group renders as a collapsible disclosure, closed until
    /// any of the group's fields holds a value (e.g. the hero mascot).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(default)]
    pub(crate) collapsible: bool,
    /// `null` is a valid value: the document may leave the field unset
    /// (for the spaces section's count, every public space).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(default)]
    pub(crate) optional: bool,
}

#[derive(Serialize, Default, schemars::JsonSchema)]
pub struct ShowWhen {
    pub(crate) field: &'static str,
    pub(crate) eq: serde_json::Value,
}
