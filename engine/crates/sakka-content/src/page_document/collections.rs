//! Feed selection and presentation choices shared by pages and space Portals.
//! A missing count consumes the remaining pool; it never denotes pagination.

use super::*;

pub(super) fn post_count() -> Option<u32> {
    Some(6)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PostsAllocation {
    #[default]
    Independent,
    Remaining,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PostsPresentation {
    Cards { layout: String },
    Section { style: String },
}

impl Default for PostsPresentation {
    fn default() -> Self {
        Self::Cards {
            layout: "cards".into(),
        }
    }
}

pub(super) fn validate_posts(
    count: Option<u32>,
    allocation: PostsAllocation,
    presentation: &PostsPresentation,
    pagination: bool,
) -> Result<()> {
    match count {
        None if allocation != PostsAllocation::Remaining || pagination => {
            bail!("All remaining posts requires a non-paginated remaining feed")
        }
        Some(n)
            if n > 100 || (n == 0 && (pagination || allocation == PostsAllocation::Remaining)) =>
        {
            bail!("Invalid posts count")
        }
        _ => {}
    }
    let id = match presentation {
        PostsPresentation::Cards { layout } => layout,
        PostsPresentation::Section { style } => style,
    };
    if !valid_identifier(id) {
        bail!("Invalid posts presentation");
    }
    Ok(())
}
