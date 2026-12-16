//! One request per process, using only the inputs supplied over stdin: a
//! document to compile, an SVG to validate, an uploaded image to clean, a WebP
//! variant to make, or a social card to draw. This entry has no configuration,
//! database, cache or publication access.

#[cfg(any(feature = "serve", test))]
use crate::compiler_process::MAX_RASTER_INPUT_BYTES;
use crate::compiler_process::raster::{self, CardInput, CardOutcome, fit_text};
#[cfg(any(feature = "serve", test))]
use crate::compiler_process::raster::{CleanOutcome, CleanRequest, WebpOutcome, WebpRequest};
use crate::compiler_process::{CompileError, MAX_DIAGNOSTIC_BYTES, MAX_HTML_BYTES, protocol};
use sakka_content::render::og;
use std::ffi::OsString;
use std::io::{Read, Write};

pub(crate) const WORKER_ARGUMENT: &str = "--sakka-compiler-worker-v2";

pub(crate) fn dispatch_worker(args: &[OsString]) -> Option<anyhow::Result<()>> {
    if args.get(1).is_none_or(|arg| arg != WORKER_ARGUMENT) {
        return None;
    }
    Some(if args.len() != 2 {
        Err(anyhow::anyhow!("Invalid compiler invocation"))
    } else {
        run_worker(std::io::stdin().lock(), std::io::stdout().lock()).map_err(Into::into)
    })
}

pub(crate) fn run_worker(mut input: impl Read, mut output: impl Write) -> Result<(), CompileError> {
    let request = match protocol::read_worker_request(&mut input)? {
        protocol::WorkerRequest::Compile(request) => request,
        protocol::WorkerRequest::Svg(data) => {
            let is_static = sakka_content::svg::is_static_svg(&data);
            return protocol::write_svg_verdict(&mut output, is_static);
        }
        #[cfg(any(feature = "serve", test))]
        protocol::WorkerRequest::Clean(request) => {
            return raster::write_clean_outcome(&mut output, &clean(request));
        }
        #[cfg(any(feature = "serve", test))]
        protocol::WorkerRequest::Webp(request) => {
            return raster::write_webp_outcome(&mut output, &webp(request));
        }
        protocol::WorkerRequest::Card(input) => {
            return raster::write_card_outcome(&mut output, &card(input));
        }
    };
    let result = sakka_content::compiler::typst_compiler::compile_document(&request)
        .map_err(|error| {
            let mut message = error.to_string();
            message.truncate(message.floor_char_boundary(MAX_DIAGNOSTIC_BYTES));
            CompileError::Source(message)
        })
        .and_then(|html| {
            if html.len() > MAX_HTML_BYTES {
                Err(CompileError::OutputLimit)
            } else {
                Ok(html)
            }
        });
    protocol::write_response(&mut output, &result)
}

/// Any `sanitize_image` error, from decoding or re-encoding, is an answer for
/// the uploader, not a worker failure.
/// A cleaned image too large to return fails in the response writer.
#[cfg(any(feature = "serve", test))]
fn clean(request: CleanRequest) -> CleanOutcome {
    match baitai_media::sanitize_image(&request.data, &request.filename) {
        Ok(None) => CleanOutcome::Unchanged,
        Ok(Some(cleaned)) => CleanOutcome::Cleaned(cleaned),
        Err(error) => CleanOutcome::Refused(fit_text(error.to_string())),
    }
}

/// Any `to_webp` error, from decoding, a decoder limit or encoding, is
/// returned as the reason no variant was made.
#[cfg(any(feature = "serve", test))]
fn webp(request: WebpRequest) -> WebpOutcome {
    match baitai_media::image::to_webp(&request.data, request.quality) {
        Ok(None) => WebpOutcome::NotSmaller,
        Ok(Some(webp)) if webp.len() > MAX_RASTER_INPUT_BYTES => {
            WebpOutcome::Refused("WebP variant exceeds the size limit".into())
        }
        Ok(Some(webp)) => WebpOutcome::Variant(webp),
        Err(error) => WebpOutcome::Refused(fit_text(format!("{error:#}"))),
    }
}

/// An icon that cannot be read is left out with a warning; a cover that cannot
/// be read refuses the card. A card too large to return fails in the response
/// writer.
fn card(input: CardInput) -> CardOutcome {
    let CardInput { text, icon, cover } = input;
    let mut warning = None;
    let icon = icon.and_then(|icon| match og::prepare_icon(&icon) {
        Ok(icon) => Some(icon),
        Err(error) => {
            warning = Some(fit_text(format!(
                "site icon left out of the social card: {error}"
            )));
            None
        }
    });
    let colors = og::ThemeColors {
        bg: text.bg,
        fg: text.fg,
        accent: text.accent,
    };
    let drawn = if text.site_card {
        og::generate_site_card(&text.site_title, &text.summary, &colors, icon.as_deref())
    } else {
        og::generate_og_image(&og::OgParams {
            site_title: &text.site_title,
            title: &text.title,
            summary: &text.summary,
            space_name: &text.space_name,
            category_name: &text.category_name,
            date: &text.date,
            tags: &text.tags,
            colors: &colors,
            icon_png: icon.as_deref(),
            cover_bytes: cover.as_deref(),
            cover_focal: text.cover_focal,
        })
    };
    match drawn {
        Ok(png) => CardOutcome::Drawn { png, warning },
        Err(error) => CardOutcome::Refused(fit_text(error.to_string())),
    }
}
