//! Strict JSON messages keep JavaScript surrogate validation at the boundary.

use crate::{ParseError, RawEdit};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Request {
    Open {
        revision: u64,
        body: String,
    },
    Edit {
        base_revision: u64,
        revision: u64,
        edits: Vec<RawEdit>,
    },
}

pub(crate) fn parse(json: &str) -> Result<Request, ParseError> {
    if json.len() > 8 * 1024 * 1024 {
        return Err(ParseError::Limit);
    }
    serde_json::from_str(json).map_err(|_| ParseError::InvalidRequest)
}

pub(crate) fn open_request(json: &str) -> Result<(u64, String), ParseError> {
    let Request::Open { revision, body } = parse(json)? else {
        return Err(ParseError::InvalidRequest);
    };
    crate::validate_source(revision, &body)?;
    Ok((revision, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_preserves_valid_surrogate_pairs_and_rejects_invalid_ones() {
        let request = parse(r#"{"kind":"open","revision":1,"body":"\ud83d\ude00"}"#).unwrap();
        assert!(matches!(request, Request::Open { revision: 1, body } if body == "😀"));
        for bad in [
            r#"{"kind":"open","revision":1,"body":"\ud800"}"#,
            r#"{"kind":"open","revision":1,"body":"ok","extra":true}"#,
            r#"{"kind":"open","revision":1.5,"body":"ok"}"#,
        ] {
            assert!(matches!(parse(bad), Err(ParseError::InvalidRequest)));
        }
    }

    #[test]
    fn edit_json_uses_guarded_raw_ranges() {
        let request = parse(r#"{"kind":"edit","baseRevision":1,"revision":2,"edits":[{"range":{"from":0,"to":1},"expected":"a","insert":"b"}]}"#).unwrap();
        assert!(
            matches!(request, Request::Edit { base_revision: 1, revision: 2, edits } if edits[0].insert == "b")
        );
    }
}

#[cfg(test)]
mod open_guard_tests {
    use super::*;
    #[test]
    fn validates_reopen_before_discarding_a_healthy_parser_cache() {
        let text = "Hello\r\n😀 #unknown(9)";
        let json = serde_json::json!({"kind":"open","revision":7,"body":text}).to_string();
        assert_eq!(open_request(&json), Ok((7, text.into())));
        let oversized =
            serde_json::json!({"kind":"open","revision":8,"body":"x".repeat(4 * 1024 * 1024 + 1)})
                .to_string();
        assert_eq!(open_request(&oversized), Err(ParseError::Limit));
        assert_eq!(
            open_request(r#"{"kind":"open","revision":9007199254740992,"body":"x"}"#),
            Err(ParseError::InvalidRevision)
        );
        assert_eq!(
            open_request(r#"{"kind":"edit","baseRevision":1,"revision":2,"edits":[]}"#),
            Err(ParseError::InvalidRequest)
        );
    }
}
