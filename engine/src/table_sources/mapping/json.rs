//! Borrowed JSON numeric lexemes for table mapping only. Serde validates the
//! document and decodes strings; bounded container traversal also validates
//! unselected branches without changing global JSON number serialization.

use std::borrow::Cow;
use std::collections::BTreeMap;

use sakka_content::source_error::SourceError;
use serde_json::value::RawValue;

use crate::table_sources::mapping::invalid;
use serde::de::{Deserializer, MapAccess, Visitor};

pub(super) enum JsonValue<'a> {
    Object(BTreeMap<String, Self>),
    Array(Vec<Self>),
    Scalar(Cow<'a, str>),
}

impl<'a> JsonValue<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> Result<Self, SourceError> {
        let raw: &RawValue =
            serde_json::from_slice(bytes).map_err(|_| invalid("Source is not valid UTF-8 JSON"))?;
        Self::from_raw(raw, 0)
    }

    fn from_raw(raw: &'a RawValue, depth: usize) -> Result<Self, SourceError> {
        // RawValue validates syntax without descending through serde's normal
        // recursion counter. Match its default 127-container nesting ceiling,
        // including branches no mapping pointer selects.
        let text = raw.get();
        match text.as_bytes()[0] {
            b'{' | b'[' if depth >= 127 => Err(invalid("JSON nesting is too deep")),
            b'{' => {
                let mut deserializer = serde_json::Deserializer::from_str(text);
                deserializer
                    .deserialize_map(ObjectVisitor { depth })
                    .map(Self::Object)
                    .map_err(|_| invalid("Source is not valid UTF-8 JSON"))
            }
            b'[' => {
                let array: Vec<&RawValue> = serde_json::from_str(text)
                    .map_err(|_| invalid("Source is not valid UTF-8 JSON"))?;
                array
                    .into_iter()
                    .map(|value| Self::from_raw(value, depth + 1))
                    .collect::<Result<_, _>>()
                    .map(Self::Array)
            }
            b'"' => serde_json::from_str::<String>(text)
                .map(|text| Self::Scalar(Cow::Owned(text)))
                .map_err(|_| invalid("Source is not valid UTF-8 JSON")),
            b'n' => Ok(Self::Scalar(Cow::Borrowed(""))),
            _ => Ok(Self::Scalar(Cow::Borrowed(text))),
        }
    }

    pub(super) fn pointer(&self, pointer: &str) -> Option<&Self> {
        if pointer.is_empty() {
            return Some(self);
        }
        let mut value = self;
        for token in pointer.strip_prefix('/')?.split('/') {
            let key = token.replace("~1", "/").replace("~0", "~");
            value = match value {
                Self::Object(object) => object.get(&key)?,
                Self::Array(array) => {
                    // RFC6901 array indices, matching serde_json::Value::pointer.
                    if key.starts_with('+') || (key.starts_with('0') && key.len() != 1) {
                        return None;
                    }
                    array.get(key.parse::<usize>().ok()?)?
                }
                Self::Scalar(_) => return None,
            };
        }
        Some(value)
    }

    pub(super) fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(array) => Some(array),
            _ => None,
        }
    }

    pub(super) fn as_scalar(&self) -> Option<&str> {
        match self {
            Self::Scalar(text) => Some(text),
            _ => None,
        }
    }
}

struct ObjectVisitor {
    depth: usize,
}

impl<'de> Visitor<'de> for ObjectVisitor {
    type Value = BTreeMap<String, JsonValue<'de>>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut object = BTreeMap::new();
        while let Some((key, raw)) = map.next_entry::<String, &'de RawValue>()? {
            // Validate every value before duplicate keys overwrite earlier ones,
            // preserving serde_json::Value's last-key-wins lookup behavior.
            let value =
                JsonValue::from_raw(raw, self.depth + 1).map_err(serde::de::Error::custom)?;
            object.insert(key, value);
        }
        Ok(object)
    }
}
