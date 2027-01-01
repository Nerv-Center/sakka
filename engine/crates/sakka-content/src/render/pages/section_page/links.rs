//! Resolve authored destinations before passing ordinary URL fields to templates.
//! A destination the build left out or in a private space gives an empty URL:
//! the template skips that button or CTA and draws that image or slide without
//! a link.
use super::*;
use crate::navigation::{
    ContentKey,
    resolve::{PublishedDestinationIndex, resolve_rich_text},
};

pub(super) fn resolve(
    section: &PageSection,
    data: &mut serde_json::Value,
    index: &PublishedDestinationIndex,
    owner: Option<&ContentKey>,
) -> Result<()> {
    let url = |target: &Option<crate::navigation::Destination>,
               section: &Option<String>|
     -> Result<Option<String>> {
        target
            .as_ref()
            .map(|target| {
                index
                    .resolve_published(target, owner, section.as_deref())
                    .map(Option::unwrap_or_default)
            })
            .transpose()
    };
    match &section.props {
        PageSectionProps::Hero {
            cta_target,
            cta_section_id,
            buttons,
            ..
        } => {
            if let Some(value) = url(cta_target, cta_section_id)? {
                data["cta_url"] = value.into();
            }
            for (i, button) in buttons.iter().enumerate() {
                if let Some(value) = url(&button.target, &button.section_id)? {
                    data["buttons"][i]["url"] = value.into();
                }
            }
        }
        PageSectionProps::Buttons { body, items, .. } => {
            data["body"] = resolve_rich_text(body, &section.links, index, owner)?.into();
            for (i, button) in items.iter().enumerate() {
                if let Some(value) = url(&button.target, &button.section_id)? {
                    data["items"][i]["url"] = value.into();
                }
            }
        }
        PageSectionProps::Text { body, .. } => {
            data["body"] = resolve_rich_text(body, &section.links, index, owner)?.into();
        }
        PageSectionProps::Gallery { images, .. } => {
            for (i, image) in images.iter().enumerate() {
                if let Some(value) = url(&image.target, &image.section_id)? {
                    data["images"][i]["url"] = value.into();
                }
            }
        }
        PageSectionProps::Carousel { slides, .. } => {
            for (i, slide) in slides.iter().enumerate() {
                data["slides"][i]["body"] =
                    resolve_rich_text(&slide.body, &section.links, index, owner)?.into();
                if let Some(value) = url(&slide.target, &slide.section_id)? {
                    data["slides"][i]["url"] = value.into();
                }
            }
        }
        _ => {}
    }
    Ok(())
}
