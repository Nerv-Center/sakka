//! Declarative settings manifest: the single source of truth for every
//! instance/space/user-scoped setting — its key, storage backend, value
//! type, and access flags.
//!
//! This module is dependency-free (no axum/db, just `serde_json`) so both
//! the manifest data and its `validate_patch` validation engine can be unit
//! tested in isolation. Future endpoint handlers wrap `validate_patch` with
//! the axum/db plumbing that actually persists a value; a separate codegen
//! pipeline consumes the manifest data to emit the frontend's typed client.
//! A setting that isn't declared here doesn't exist to the scoped settings
//! API — the class of bug where a control silently drops its value on save
//! (hand-maintained parallel lists falling out of sync) becomes
//! unrepresentable by construction rather than a matter of remembering to
//! update every call site.
//!
//! Covers all three scopes: instance (site-wide defaults), space (per-space
//! overrides, three of which inherit an instance default when unset), and
//! user (per-user editor/appearance preferences).

/// Which axis of the product a setting belongs to. Determines which store
/// backs the value and who may read/write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingScope {
    /// An instance-wide default.
    Instance,
    /// A per-space override.
    Space,
    /// A per-user preference.
    User,
}

/// The physical storage backend a setting's value lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    /// The instance key/value settings table.
    Kv,
    /// `sakka.toml`, the process config file. A key the process reads only
    /// at startup carries `SettingFlag::RestartRequired`.
    Toml,
    /// A typed column on the `spaces` table.
    SpaceColumn,
    /// A typed column on the per-user preferences table.
    UserPref,
}

/// The shape a setting's value takes, and the constraints its type implies.
#[derive(Debug, Clone, Copy)]
pub enum SettingType {
    Bool,
    /// Unsigned integer; inclusive bounds on both ends.
    UInt {
        min: u64,
        max: u64,
    },
    Int,
    /// Floating point; inclusive bounds on both ends.
    Float {
        min: f64,
        max: f64,
    },
    Str,
    /// One of a fixed set of string values.
    Enum {
        allowed: &'static [&'static str],
    },
    /// A JSON-shaped value; further constraints (if any) live in
    /// `SettingDef::validate`.
    Json,
}

/// Access/behavior flags orthogonal to a setting's type and storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingFlag {
    /// Write-only: never returned by a GET, always excluded from exports.
    Secret,
    /// Changing this value has no effect until the process restarts.
    RestartRequired,
    /// The static site build reads this value, so the public pages show it
    /// only after a rebuild. Saving it through the instance PATCH requests
    /// one. Instance scope only: a space PATCH rebuilds for every key.
    RebuildRequired,
    /// Only visible/settable to an authenticated admin — anonymous callers
    /// never see even a default value (fingerprinting risk).
    AdminPrivate,
    /// Changing this value requires explicit operator permission.
    OperatorOnly,
    /// Not exposed through any settings API — server-managed only.
    Internal,
    /// Must always hold a value; clearing it is rejected.
    Required,
    /// A space presentation field governed by the per-space customization
    /// delegation policy.
    Presentation,
}

/// One declared setting: its key, scope, storage, type, and access rules.
///
/// `SettingDef` values only ever exist as `const`/`static` data (see
/// `MANIFEST`) — there's no runtime construction path, so every field is
/// `'static`.
#[derive(Debug, Clone, Copy)]
pub struct SettingDef {
    /// Canonical dotted key, e.g. `"site.title"`. Stable API surface —
    /// renaming a key here is a breaking change for its store scope.
    pub key: &'static str,
    pub scope: SettingScope,
    /// UI grouping only; has no bearing on storage or validation.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the test-built frontend metadata exporter"
        )
    )]
    pub section: &'static str,
    pub ty: SettingType,
    pub flags: &'static [SettingFlag],
    pub store: Store,
    /// The pre-manifest field name this key replaces, if any — lets a
    /// one-time migration gate assert every legacy key survived the move.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the metadata exporter and migration parity tests"
        )
    )]
    pub legacy_field: Option<&'static str>,
    /// For space-scope keys only: the instance key this setting inherits
    /// from when no space-level override is set.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Read by the metadata exporter and inheritance parity tests"
        )
    )]
    pub inherits_instance: Option<&'static str>,
    /// Extra validation beyond what `ty` alone expresses (e.g. "is this
    /// string valid JSON matching a particular shape").
    pub validate: Option<fn(&serde_json::Value) -> Result<(), String>>,
    /// Rewrites an incoming value before `ty` coercion and `validate` see it,
    /// so the rewritten value is what gets checked and stored (e.g. dropping
    /// a trailing slash from `base_url`).
    pub normalize: Option<fn(&serde_json::Value) -> serde_json::Value>,
}

impl SettingDef {
    /// Whether this setting carries a given access/behavior flag.
    pub fn has(&self, f: SettingFlag) -> bool {
        self.flags.contains(&f)
    }
}

/// Look up a manifest entry by scope and key.
///
/// `O(n)` linear scan — the manifest is small (tens of entries, growing to
/// low hundreds) and lookups aren't a hot path, so a `HashMap` index would
/// be premature.
pub fn find(scope: SettingScope, key: &str) -> Option<&'static SettingDef> {
    MANIFEST.iter().find(|d| d.scope == scope && d.key == key)
}

/// Validates `site.custom_snippets`: the stored string must itself be a
/// JSON-encoded array — matches the current `update_settings` handling, which
/// `serde_json::from_str`s the payload into a `Vec<serde_json::Value>` before
/// persisting it.
fn json_array(v: &serde_json::Value) -> Result<(), String> {
    parse_json_array(v).map(|_| ())
}

fn parse_json_array(v: &serde_json::Value) -> Result<Vec<serde_json::Value>, String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    match serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))? {
        serde_json::Value::Array(items) => Ok(items),
        _ => Err("expected a JSON array".into()),
    }
}

/// Validates `site.nav_links`: a JSON-encoded array like [`json_array`], where
/// each link leads to a path of this site or has a scheme that opens a page, a
/// mail or a call. Every page writes the address into `href`, where another
/// scheme can run script.
fn nav_links(v: &serde_json::Value) -> Result<(), String> {
    for (index, link) in parse_json_array(v)?.iter().enumerate() {
        let Some(url) = link.get("url").and_then(|url| url.as_str()) else {
            continue;
        };
        if sakka_content::page_document::validate_url(url, false).is_err() {
            return Err(format!(
                "link {} must be a path on this site or start with https://, http://, \
                 mailto: or tel:",
                index + 1
            ));
        }
    }
    Ok(())
}

/// Validates `security.mac_config` (instance scope): the stored string must
/// deserialize as a `sakka_auth::mac::MacConfig` — the same parse the
/// WAN-MFA floor runs against this key's value on every login
/// (`sakka_db::mac::load_config`, consumed by `enforce_admin_wan_mfa` in
/// `engine/src/api/auth.rs`). A malformed value must be rejected at write
/// time rather than silently discovered at the next login attempt. Ported
/// verbatim from the write-only secrets endpoint's inline check
/// (`put_instance_secret` in `settings_scoped.rs`, before this key moved off
/// `Secret`): the error is a bare, sanitized "invalid mac_config JSON" — no
/// serde parse detail, which would otherwise echo fragments of the
/// submitted JSON back to the caller.
fn mac_config(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    serde_json::from_str::<sakka_auth::mac::MacConfig>(s)
        .map(|_| ())
        .map_err(|_| "invalid mac_config JSON".to_string())
}

/// Normalizes `base_url` (instance scope) before it is checked and stored:
/// one trailing slash is dropped, because every consumer appends `/path`.
fn base_url_without_trailing_slash(v: &serde_json::Value) -> serde_json::Value {
    match v.as_str() {
        Some(s) => serde_json::Value::String(sakka_content::config::trim_base_url(s).to_string()),
        None => v.clone(),
    }
}

/// Validates `base_url` (instance scope). Empty means "not set": public
/// links stay root-relative and startup falls back to localhost for
/// passkeys and CORS. Anything else must be an absolute `http`/`https` URL
/// that feeds, sitemaps, social cards and page links can append `/path` to,
/// so it may not carry a user name, query or fragment, nor still end with a
/// slash once `base_url_without_trailing_slash` has dropped one.
/// The host must be a name: startup refuses to run with an IP address here,
/// because passkeys need a domain as their relying-party ID
/// (`serve::bootstrap`). Spaces are checked on the raw string, because
/// `Url::parse` silently drops spaces, tabs and newlines that would
/// otherwise be stored and copied into every link.
fn base_url(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() {
        return Ok(());
    }
    // Judge the shape without surrounding spaces, so a pasted URL with a
    // stray space gets the space message below rather than this one.
    let candidate = s.trim();
    let is_http = ["http://", "https://"].iter().any(|prefix| {
        candidate
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    });
    let url = url::Url::parse(candidate)
        .ok()
        .filter(|_| is_http)
        .ok_or("must be an absolute URL that starts with http:// or https://")?;
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("must not contain spaces".into());
    }
    if url.domain().is_none() {
        return Err("must use a host name, not an IP address".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("must not contain a user name, query or fragment".into());
    }
    if s.ends_with('/') {
        return Err("must not end with a slash".into());
    }
    Ok(())
}

// ── Space-scope field validators ────────────────────────────────────────
//
// `spaces.rs`'s legacy `update()`/`update_settings` handlers ran these same
// checks inline before persisting a space row. They're pure (no `state`, no
// cross-field context — unlike `settings_scoped.rs`'s `check_crawler_cross_field`,
// which needs a loaded setting and so lives in the apply layer instead), so
// they belong here as ordinary manifest `validate` hooks: the single path
// every space-scope write goes through (`validate_patch`), rather than logic
// a handler could forget to call.

/// A space name must keep at least one character that is not white space.
/// Creation refuses these names too, since they leave nothing to build a slug
/// from; creation sets no maximum length, so neither does a rename. Shared by
/// the `name` hook below (space settings PATCH) and `PUT /api/spaces/{slug}`.
pub(crate) fn check_space_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        Err("Space name must not be empty")
    } else {
        Ok(())
    }
}

/// Validates `name` (space scope) with [`check_space_name`].
fn space_name(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    check_space_name(s).map_err(str::to_string)
}

/// Pure path-traversal / shape check for a media filename (e.g. `photo.jpg`
/// or `space/photo.jpg`) — rejects empty strings, path traversal, null
/// bytes, backslashes, and values without a file extension. Shared by
/// `mod.rs`'s `validate_media_filename` (the `ApiError`-flavored wrapper
/// every media upload/rename/cover-set call site uses) and this manifest's
/// own `cover`/`cover_video` validate hook below, so there is exactly one
/// place that knows which filenames are safe rather than two independently
/// -maintained copies of a path-traversal check. Lives here (not `mod.rs`)
/// because this module is dependency-free (no axum/`ApiError`) by design —
/// `mod.rs` delegates to it, not the other way around.
pub(crate) fn is_safe_media_filename(s: &str) -> bool {
    !s.is_empty()
        && !s.contains('\0')
        && !s.contains('\\')
        && !s.contains("..")
        && !s.starts_with('/')
        && s.contains('.')
        && s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

/// Validates `cover`/`cover_video` (space scope): a non-empty value must
/// pass `is_safe_media_filename`. An empty string is a no-op — space scope's
/// clear-to-inherit convention — matching the legacy handlers'
/// `if !cover.is_empty() { validate_media_filename(&cover)?; }` guard, which
/// never called the check at all for an empty value.
fn media_filename(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || is_safe_media_filename(s) {
        Ok(())
    } else {
        Err(format!("invalid media filename: '{s}'"))
    }
}

/// Validates `card_label` (space scope): 40 characters or fewer. Ported from
/// `spaces.rs`'s legacy `check_card_identity`.
fn card_label(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.chars().count() > 40 {
        Err("Line above title must be 40 characters or fewer".to_string())
    } else {
        Ok(())
    }
}

/// A space accent color is empty (clear, so the theme accent shows) or a
/// 3- or 6-digit hex color led by `#`, the forms the admin color input
/// produces. The card template writes it into a `style` attribute, so nothing
/// looser gets through. Shared by the `accent_color` hook below (space
/// settings PATCH) and space create and update.
pub(crate) fn check_accent_color(accent: &str) -> Result<(), &'static str> {
    let ok = accent.is_empty()
        || accent
            .strip_prefix('#')
            .filter(|h| h.len() == 3 || h.len() == 6)
            .is_some_and(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
    if ok {
        Ok(())
    } else {
        Err("Accent color must be a hex color like #21bc6b")
    }
}

/// Validates `accent_color` (space scope) with [`check_accent_color`].
fn accent_color(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    check_accent_color(s).map_err(str::to_string)
}

/// Validates `card_source` (space scope): empty (clear) or a known
/// `CARD_SOURCES` catalog value. Ported from `spaces.rs`'s legacy
/// `check_card_source`.
fn card_source(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || sakka_content::content::space::CARD_SOURCES.contains(&s) {
        Ok(())
    } else {
        Err("Choose Auto, Identity card, Video or Animation as the card source.".to_string())
    }
}

/// Validates `card_animation` (space scope): empty (clear) or a known
/// `CARD_ANIMATIONS` catalog value. Ported from `spaces.rs`'s legacy
/// `check_card_source`.
fn card_animation(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a string")?;
    if s.is_empty() || sakka_content::content::space::CARD_ANIMATIONS.contains(&s) {
        Ok(())
    } else {
        Err("Choose one of the listed animations.".to_string())
    }
}

/// Validates `sections` (space scope): the stored string must deserialize
/// into a `Vec<Section>` that passes the engine's own `validate_sections`
/// (known section types, in-range allocation props) — not just "is this
/// JSON-encoded array" (`json_array`'s shape-only check, still used by the
/// unrelated instance-scope `site.custom_snippets`/`site.nav_links` keys).
/// Ported from `spaces.rs`'s legacy `check_sections`, so the scoped PATCH
/// endpoint can't persist a `sections_json` blob the theme engine doesn't
/// understand — the exact regression `check_sections` itself was written to
/// close for the legacy handlers.
fn sections_shape(v: &serde_json::Value) -> Result<(), String> {
    let s = v.as_str().ok_or("expected a JSON-encoded string")?;
    let sections: Vec<sakka_content::content::space::Section> =
        serde_json::from_str(s).map_err(|e| format!("invalid sections JSON: {e}"))?;
    sakka_content::content::space::validate_sections(&sections)
}

mod entries;

pub use entries::MANIFEST;

/// Serializes [`MANIFEST`] to the metadata shape the frontend codegen chain
/// consumes: `schema_export::export::export_settings_manifest` writes this
/// to `engine/schema/settings_manifest.meta.json`, and
/// `web/scripts/gen-contracts.mjs` turns that into
/// `web/src/api/generated/settings-manifest.ts`. Mirrors every `SettingDef`
/// field except `validate` and `normalize` — a `fn` pointer can't be
/// serialized, and their rules are enforced server-side by
/// [`validate_patch`] regardless of what the client knows.
///
/// `Option` fields (`legacy_field`, `inherits_instance`, and `UInt`'s `max`
/// when it's the unbounded sentinel below) are omitted entirely rather than
/// emitted as `null`, so the generated TS type marks them optional
/// (`field?: T`) instead of nullable. `UInt`'s `min` is omitted when it is
/// 0, the type's own floor, so only a real lower bound reaches the client.
///
/// `UInt { max: u64::MAX }` is this manifest's spelling of "no upper bound"
/// (see [`SettingType::UInt`]). But every consumer of this JSON is a JS/TS
/// runtime that parses numbers as IEEE-754 doubles, which cannot represent
/// `u64::MAX` exactly (it loses precision above 2^53) — emitting it as a
/// number would silently round to a nearby-but-wrong value instead of
/// round-tripping. Omitting `max` for that sentinel sidesteps the lossy
/// encoding: an absent bound means unbounded. `u32::MAX` (used by
/// `media.convert.video.max_height`) fits an `f64` exactly and is emitted
/// normally.
#[cfg(test)]
pub fn manifest_meta_json() -> serde_json::Value {
    fn scope_str(s: SettingScope) -> &'static str {
        match s {
            SettingScope::Instance => "instance",
            SettingScope::Space => "space",
            SettingScope::User => "user",
        }
    }
    fn flag_str(f: SettingFlag) -> &'static str {
        match f {
            SettingFlag::Secret => "secret",
            SettingFlag::RestartRequired => "restart_required",
            SettingFlag::RebuildRequired => "rebuild_required",
            SettingFlag::AdminPrivate => "admin_private",
            SettingFlag::OperatorOnly => "operator_only",
            SettingFlag::Internal => "internal",
            SettingFlag::Required => "required",
            SettingFlag::Presentation => "presentation",
        }
    }
    fn type_json(ty: &SettingType) -> serde_json::Value {
        match *ty {
            SettingType::Bool => serde_json::json!({ "kind": "bool" }),
            SettingType::UInt { min, max } => {
                let mut obj = serde_json::Map::new();
                obj.insert("kind".into(), "uint".into());
                if min != 0 {
                    obj.insert("min".into(), min.into());
                }
                if max != u64::MAX {
                    obj.insert("max".into(), max.into());
                }
                serde_json::Value::Object(obj)
            }
            SettingType::Int => serde_json::json!({ "kind": "int" }),
            SettingType::Float { min, max } => {
                serde_json::json!({ "kind": "float", "min": min, "max": max })
            }
            SettingType::Str => serde_json::json!({ "kind": "str" }),
            SettingType::Enum { allowed } => {
                serde_json::json!({ "kind": "enum", "allowed": allowed })
            }
            SettingType::Json => serde_json::json!({ "kind": "json" }),
        }
    }

    let entries: Vec<serde_json::Value> = MANIFEST
        .iter()
        .map(|d| {
            let mut obj = serde_json::Map::new();
            obj.insert("key".into(), d.key.into());
            obj.insert("scope".into(), scope_str(d.scope).into());
            obj.insert("section".into(), d.section.into());
            obj.insert("type".into(), type_json(&d.ty));
            let flags: Vec<serde_json::Value> =
                d.flags.iter().map(|f| flag_str(*f).into()).collect();
            obj.insert("flags".into(), serde_json::Value::Array(flags));
            if let Some(legacy) = d.legacy_field {
                obj.insert("legacy_field".into(), legacy.into());
            }
            if let Some(inst) = d.inherits_instance {
                obj.insert("inherits_instance".into(), inst.into());
            }
            serde_json::Value::Object(obj)
        })
        .collect();
    serde_json::Value::Array(entries)
}

/// One key/value pair from an incoming PATCH request, resolved against the
/// manifest and coerced to its canonical string encoding — the same shape
/// every store (`Kv`, `SpaceColumn`, `UserPref`) persists. `value: None`
/// means "clear this space-level override back to its inherited instance
/// default" (see `SettingDef::inherits_instance`); it only ever occurs for
/// a `SettingScope::Space` key that isn't `SettingFlag::Required`.
#[derive(Debug)]
pub struct ValidatedEntry {
    pub def: &'static SettingDef,
    pub value: Option<String>,
}

/// Human-readable description of a `SettingType`'s accepted shape, used to
/// build the `"'{key}': expected {type}"` error. Bounds/allowed values are
/// baked into the description itself, since an out-of-range number or a
/// not-in-enum string is reported the same way as a shape mismatch — both
/// are just "not a valid value of this type".
fn describe_type(ty: &SettingType) -> String {
    match ty {
        SettingType::Bool => "bool".to_string(),
        SettingType::UInt { min, max } => format!("uint ({min}..={max})"),
        SettingType::Int => "int".to_string(),
        SettingType::Float { min, max } => format!("float ({min}..={max})"),
        SettingType::Str => "string".to_string(),
        SettingType::Enum { allowed } => format!("one of {allowed:?}"),
        SettingType::Json => "a JSON-encoded string".to_string(),
    }
}

/// Coerces a JSON value to `ty`'s canonical string encoding, applying
/// bounds/membership checks along the way. `None` covers every failure mode
/// (wrong JSON shape, out-of-range number, not-in-enum string) — the caller
/// turns that into a single `"expected {type}"` error, since `describe_type`
/// already spells out the bound/allowed values for whichever went wrong.
///
/// Bool/UInt/Int/Float accept both the native JSON shape and its string
/// encoding (`true`/`"true"`, `14`/`"14"`) — user-pref callers send
/// everything as strings today. Bool also accepts the legacy `"1"`/`"0"`
/// strings verbatim (see the Bool arm below for why). Str/Enum/Json only
/// ever accept a JSON string; a JSON object/array/number/bool is always a
/// type mismatch there.
fn coerce(ty: &SettingType, value: &serde_json::Value) -> Option<String> {
    match ty {
        SettingType::Bool => match value {
            serde_json::Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
            serde_json::Value::String(s) if s == "true" => Some("true".to_string()),
            serde_json::Value::String(s) if s == "false" => Some("false".to_string()),
            // Legacy '1'/'0' vocabulary: `EditorSettingsDialog.vue`'s seven
            // editor toggles (split-locked, word-wrap, line-numbers,
            // show-whitespace, tab-moves-focus, vim-mode, spell-check) write
            // these exact strings and read them back with `=== '1'`, and
            // existing `user_preferences` rows already store '1'/'0' from
            // the legacy preferences endpoint, which accepted any string —
            // like `default_visibility`'s `""` above, previously-legal wire
            // vocabulary must stay legal. Preserved verbatim rather than
            // canonicalized to "true"/"false": `decode`'s Bool arm (in
            // `settings_scoped.rs`) passes any non-"true"/"false" string
            // through unchanged, so verbatim storage keeps the read-back
            // comparison working exactly as it did against the legacy
            // endpoint.
            serde_json::Value::String(s) if s == "1" || s == "0" => Some(s.clone()),
            _ => None,
        },
        SettingType::UInt { min, max } => {
            let n = match value {
                serde_json::Value::Number(n) => n.as_u64(),
                serde_json::Value::String(s) => s.parse::<u64>().ok(),
                _ => None,
            }?;
            (*min..=*max).contains(&n).then(|| n.to_string())
        }
        SettingType::Int => {
            let n = match value {
                serde_json::Value::Number(n) => n.as_i64(),
                serde_json::Value::String(s) => s.parse::<i64>().ok(),
                _ => None,
            }?;
            Some(n.to_string())
        }
        SettingType::Float { min, max } => {
            let f = match value {
                serde_json::Value::Number(n) => n.as_f64(),
                serde_json::Value::String(s) => s.parse::<f64>().ok(),
                _ => None,
            }?;
            (!f.is_nan() && !f.is_infinite() && f >= *min && f <= *max).then(|| f.to_string())
        }
        SettingType::Str | SettingType::Json => value.as_str().map(String::from),
        SettingType::Enum { allowed } => {
            let s = value.as_str()?;
            allowed.contains(&s).then(|| s.to_string())
        }
    }
}

/// Validates an entire PATCH body against the manifest for `scope`,
/// resolving each key to a `ValidatedEntry` (a canonical string, or `None`
/// to clear a space override back to its inherited default).
///
/// Fails fast on the first invalid entry, rejecting the whole request
/// together — matching the legacy `update_settings` handler's all-or-nothing
/// behavior. This function is pure (no I/O, no db) so every future
/// instance/space/user endpoint can share it: resolve the patch, decide
/// what to persist, then let the caller perform the actual write.
pub fn validate_patch(
    scope: SettingScope,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<ValidatedEntry>, String> {
    let mut out = Vec::with_capacity(patch.len());
    for (key, value) in patch {
        let def = find(scope, key)
            .ok_or_else(|| format!("unknown setting '{key}' for scope {scope:?}"))?;
        if def.has(SettingFlag::Internal) {
            return Err(format!("'{key}' is not writable"));
        }
        if def.has(SettingFlag::Secret) {
            return Err(format!("'{key}' is a secret — use the secrets endpoint"));
        }
        if value.is_null() {
            if scope == SettingScope::Space && !def.has(SettingFlag::Required) {
                out.push(ValidatedEntry { def, value: None });
                continue;
            }
            return Err(format!("'{key}': null is not allowed"));
        }
        let normalized = def.normalize.map(|normalize| normalize(value));
        let value = normalized.as_ref().unwrap_or(value);
        let canonical = coerce(&def.ty, value)
            .ok_or_else(|| format!("'{key}': expected {}", describe_type(&def.ty)))?;
        if let Some(validate_fn) = def.validate {
            validate_fn(value).map_err(|msg| format!("'{key}': {msg}"))?;
        }
        out.push(ValidatedEntry {
            def,
            value: Some(canonical),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

fn positive_integer(value: &serde_json::Value) -> Result<(), String> {
    if value.as_u64().is_some_and(|value| value > 0) {
        Ok(())
    } else {
        Err("must be greater than zero".into())
    }
}

/// The site default allowance: 0 (no limit) or at least the per-account
/// minimum. Accepts the same number or numeric string `coerce` accepts.
fn zero_or_min_allowance(value: &serde_json::Value) -> Result<(), String> {
    let bytes = value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<u64>().ok()));
    if bytes.is_some_and(|value| {
        value == 0 || value >= sakka_db::media::upload_limits::MIN_ALLOWANCE_BYTES
    }) {
        Ok(())
    } else {
        Err(format!(
            "must be 0 or at least {} bytes",
            sakka_db::media::upload_limits::MIN_ALLOWANCE_BYTES
        ))
    }
}
