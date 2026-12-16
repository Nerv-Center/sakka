//! Bounded worker frames for image cleaning, WebP variants and social cards.
//!
//! Every length is a big-endian u64, checked against its limit before
//! anything is allocated, and every frame ends at EOF. A writer refuses what
//! its reader would refuse, with the same error. Response readers remove
//! control characters from refusal and warning text. This module only moves
//! bytes; it never decodes or draws an image.

use crate::compiler_process::protocol::{IO_BUFFER_BYTES, invalid, io_error, read_utf8};
use crate::compiler_process::{
    CompileError, MAX_CARD_PNG_BYTES, MAX_CARD_TEXT_BYTES, MAX_REFUSAL_BYTES,
    MAX_STORED_IMAGE_BYTES,
};
#[cfg(any(feature = "serve", test))]
use crate::compiler_process::{MAX_MANIFEST_BYTES, MAX_RASTER_INPUT_BYTES};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, BufWriter, Read, Write};
use std::sync::Arc;

#[cfg(any(feature = "serve", test))]
pub(super) const CLEAN_REQUEST_MAGIC: &[u8; 8] = b"SAKKAI01";
#[cfg(any(feature = "serve", test))]
pub(super) const WEBP_REQUEST_MAGIC: &[u8; 8] = b"SAKKAW01";
pub(super) const CARD_REQUEST_MAGIC: &[u8; 8] = b"SAKKAO01";
#[cfg(any(feature = "serve", test))]
const CLEAN_RESPONSE_MAGIC: &[u8; 8] = b"SAKKAJ01";
#[cfg(any(feature = "serve", test))]
const WEBP_RESPONSE_MAGIC: &[u8; 8] = b"SAKKAX01";
const CARD_RESPONSE_MAGIC: &[u8; 8] = b"SAKKAP01";

#[cfg(any(feature = "serve", test))]
#[derive(Debug, PartialEq)]
pub(crate) enum CleanOutcome {
    Unchanged,
    Cleaned(Vec<u8>),
    Refused(String),
}

#[cfg(any(feature = "serve", test))]
#[derive(Debug, PartialEq)]
pub(crate) enum WebpOutcome {
    /// The variant would not be smaller than the source, so none is kept.
    NotSmaller,
    Variant(Vec<u8>),
    /// Why no variant could be made: a decode or encode error, or a limit.
    Refused(String),
}

#[derive(Debug, PartialEq)]
pub(crate) enum CardOutcome {
    Drawn {
        png: Vec<u8>,
        warning: Option<String>,
    },
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardText {
    pub site_card: bool,
    pub site_title: String,
    pub title: String,
    pub summary: String,
    pub space_name: String,
    pub category_name: String,
    pub date: String,
    pub tags: Vec<String>,
    pub bg: String,
    pub fg: String,
    pub accent: String,
    /// The cover's focal point, x and y each 0 to 10000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_focal: Option<(u16, u16)>,
}

impl CardText {
    fn text_bytes(&self) -> usize {
        [
            &self.site_title,
            &self.title,
            &self.summary,
            &self.space_name,
            &self.category_name,
            &self.date,
            &self.bg,
            &self.fg,
            &self.accent,
        ]
        .into_iter()
        .chain(&self.tags)
        .fold(0usize, |total, text| total.saturating_add(text.len()))
    }
}

/// The server's card request; the images are shared with the caller's cache.
pub(crate) struct CardRequest {
    pub text: CardText,
    pub icon: Option<Arc<Vec<u8>>>,
    pub cover: Option<Arc<Vec<u8>>>,
}

#[cfg(any(feature = "serve", test))]
#[derive(Debug, PartialEq)]
pub(crate) struct CleanRequest {
    pub filename: String,
    pub data: Vec<u8>,
}

#[cfg(any(feature = "serve", test))]
#[derive(Debug, PartialEq)]
pub(crate) struct WebpRequest {
    pub quality: f32,
    pub data: Vec<u8>,
}

/// The card request as the worker reads it.
#[derive(Debug, PartialEq)]
pub(crate) struct CardInput {
    pub text: CardText,
    pub icon: Option<Vec<u8>>,
    pub cover: Option<Vec<u8>>,
}

#[cfg(any(feature = "serve", test))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CleanManifest {
    filename: String,
}

#[cfg(any(feature = "serve", test))]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebpManifest {
    quality: f32,
}

/// `text` cut to [`MAX_REFUSAL_BYTES`] at a character boundary.
pub(crate) fn fit_text(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(MAX_REFUSAL_BYTES));
    text
}

fn read_length(input: &mut impl Read) -> Result<u64, CompileError> {
    let mut length = [0; 8];
    input.read_exact(&mut length).map_err(io_error)?;
    Ok(u64::from_be_bytes(length))
}

fn read_byte(input: &mut impl Read) -> Result<u8, CompileError> {
    let mut byte = [0];
    input.read_exact(&mut byte).map_err(io_error)?;
    Ok(byte[0])
}

fn read_magic(input: &mut impl Read, magic: &[u8; 8], what: &str) -> Result<(), CompileError> {
    let mut found = [0; 8];
    input.read_exact(&mut found).map_err(io_error)?;
    if &found == magic {
        Ok(())
    } else {
        Err(invalid(&format!("Unsupported {what}")))
    }
}

/// Reads a length and then that many bytes, giving `over` for a length above
/// `limit` before allocating. The buffer grows only as bytes arrive, doubling
/// from 64 KiB toward the length, so its capacity never exceeds the length
/// and a sender that claims a length and stops costs no memory.
fn read_sized(
    input: &mut impl Read,
    limit: usize,
    over: fn() -> CompileError,
) -> Result<Vec<u8>, CompileError> {
    const FIRST_STEP: usize = 64 * 1024;
    let length = read_length(input)?;
    if length > limit as u64 {
        return Err(over());
    }
    // At most `limit`, so it fits in usize.
    let length = length as usize;
    let mut bytes = Vec::new();
    let mut filled = 0;
    while filled < length {
        if filled == bytes.len() {
            let target = (bytes.len() * 2).max(FIRST_STEP).min(length);
            bytes.reserve_exact(target - bytes.len());
            bytes.resize(target, 0);
        }
        match input.read(&mut bytes[filled..]) {
            Ok(0) => return Err(io_error(std::io::ErrorKind::UnexpectedEof.into())),
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(bytes)
}

fn read_sized_utf8(
    input: &mut impl Read,
    limit: usize,
    over: fn() -> CompileError,
) -> Result<String, CompileError> {
    let length = read_length(input)?;
    if length > limit as u64 {
        return Err(over());
    }
    read_utf8(input, length, limit)
}

fn input_limit() -> CompileError {
    CompileError::InputLimit
}

fn output_limit() -> CompileError {
    CompileError::OutputLimit
}

/// Refusal or warning text with every control character, line and paragraph
/// separator and text direction override removed, so it can reach a log line
/// or a response unchanged.
fn read_message(input: &mut impl Read) -> Result<String, CompileError> {
    let text = read_sized_utf8(input, MAX_REFUSAL_BYTES, output_limit)?;
    Ok(text.chars().filter(|&c| !is_unsafe_in_text(c)).collect())
}

/// Whether `c` must not reach a log line or a response: a control
/// character, a line or paragraph separator or a text direction override.
pub(crate) fn is_unsafe_in_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

fn expect_end(input: &mut impl Read, what: &str) -> Result<(), CompileError> {
    let mut extra = [0];
    if input.read(&mut extra).map_err(io_error)? != 0 {
        return Err(invalid(&format!("Unexpected data after {what}")));
    }
    Ok(())
}

fn write_sized(output: &mut impl Write, bytes: &[u8]) -> Result<(), CompileError> {
    output
        .write_all(&(bytes.len() as u64).to_be_bytes())
        .map_err(io_error)?;
    output.write_all(bytes).map_err(io_error)
}

fn write_message(output: &mut impl Write, text: &str) -> Result<(), CompileError> {
    if text.len() > MAX_REFUSAL_BYTES {
        return Err(CompileError::OutputLimit);
    }
    write_sized(output, text.as_bytes())
}

/// Refuses, before a worker starts, a clean request whose name or image is
/// over its limit. A name whose JSON escaping takes the manifest over its
/// limit is refused by the writer, after the worker has started.
#[cfg(any(feature = "serve", test))]
pub(crate) fn check_clean_request(filename: &str, data: &[u8]) -> Result<(), CompileError> {
    // Bound the name before JSON escaping can expand it.
    if filename.len() > MAX_MANIFEST_BYTES || data.len() > MAX_RASTER_INPUT_BYTES {
        return Err(CompileError::InputLimit);
    }
    Ok(())
}

/// Refuses, before a worker starts, a WebP request whose quality is not a
/// finite number or whose image is over its limit.
#[cfg(any(feature = "serve", test))]
pub(crate) fn check_webp_request(quality: f32, data: &[u8]) -> Result<(), CompileError> {
    if !quality.is_finite() {
        return Err(invalid("WebP quality is not a finite number"));
    }
    if data.len() > MAX_RASTER_INPUT_BYTES {
        return Err(CompileError::InputLimit);
    }
    Ok(())
}

/// Refuses, before a worker starts, a card whose text or images are over
/// their limits. Only lengths are read, so a shared image is never copied.
/// Text whose JSON escaping takes the manifest over its limit is refused by
/// the writer, after the worker has started.
pub(crate) fn check_card_request(request: &CardRequest) -> Result<(), CompileError> {
    // Bound the text before JSON escaping can expand it.
    if request.text.text_bytes() > MAX_CARD_TEXT_BYTES {
        return Err(CompileError::InputLimit);
    }
    if [&request.icon, &request.cover]
        .into_iter()
        .flatten()
        .any(|image| image.len() > MAX_STORED_IMAGE_BYTES)
    {
        return Err(CompileError::InputLimit);
    }
    Ok(())
}

/// Refuses a WebP variant from a worker that does not start like a WebP file,
/// so a worker taken over by its input cannot have other content stored
/// under the variant's name. The bytes are not decoded.
#[cfg(any(feature = "serve", test))]
pub(crate) fn check_webp_variant(webp: &[u8]) -> Result<(), CompileError> {
    if webp.len() < 12 || &webp[..4] != b"RIFF" || &webp[8..12] != b"WEBP" {
        return Err(CompileError::Protocol(
            "Worker returned a WebP variant that is not a WebP file".into(),
        ));
    }
    Ok(())
}

/// Refuses a card from a worker that is not a PNG whose header declares the
/// social card size. The bytes are not decoded.
pub(crate) fn check_card_png(png: &[u8]) -> Result<(), CompileError> {
    // The signature, then the IHDR chunk's length (13) and type, then the
    // width and height it declares.
    const SIGNATURE_AND_IHDR: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
    let declared = |at: usize| {
        png.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
    };
    let is_card = png.starts_with(SIGNATURE_AND_IHDR)
        && declared(16) == Some(sakka_content::render::og::WIDTH)
        && declared(20) == Some(sakka_content::render::og::HEIGHT);
    if !is_card {
        return Err(CompileError::Protocol(
            "Worker returned a card that is not a social card PNG".into(),
        ));
    }
    Ok(())
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn write_clean_request(
    output: &mut impl Write,
    filename: &str,
    data: &[u8],
) -> Result<(), CompileError> {
    check_clean_request(filename, data)?;
    let manifest = serde_json::to_vec(&CleanManifest {
        filename: filename.to_owned(),
    })
    .map_err(|_| invalid("Invalid image metadata"))?;
    write_request(output, CLEAN_REQUEST_MAGIC, &manifest, data)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn write_webp_request(
    output: &mut impl Write,
    quality: f32,
    data: &[u8],
) -> Result<(), CompileError> {
    check_webp_request(quality, data)?;
    let manifest = serde_json::to_vec(&WebpManifest { quality })
        .map_err(|_| invalid("Invalid WebP metadata"))?;
    write_request(output, WEBP_REQUEST_MAGIC, &manifest, data)
}

#[cfg(any(feature = "serve", test))]
fn write_request(
    output: &mut impl Write,
    magic: &[u8; 8],
    manifest: &[u8],
    data: &[u8],
) -> Result<(), CompileError> {
    if manifest.len() > MAX_MANIFEST_BYTES {
        return Err(CompileError::InputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(magic).map_err(io_error)?;
    write_sized(&mut output, manifest)?;
    write_sized(&mut output, data)?;
    output.flush().map_err(io_error)
}

pub(crate) fn write_card_request(
    output: &mut impl Write,
    request: &CardRequest,
) -> Result<(), CompileError> {
    check_card_request(request)?;
    let images = [request.icon.as_deref(), request.cover.as_deref()];
    let manifest =
        serde_json::to_vec(&request.text).map_err(|_| invalid("Invalid card metadata"))?;
    if manifest.len() > MAX_CARD_TEXT_BYTES {
        return Err(CompileError::InputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(CARD_REQUEST_MAGIC).map_err(io_error)?;
    write_sized(&mut output, &manifest)?;
    for image in images {
        match image {
            Some(image) => {
                output.write_all(&[1]).map_err(io_error)?;
                write_sized(&mut output, image)?;
            }
            None => output.write_all(&[0]).map_err(io_error)?,
        }
    }
    output.flush().map_err(io_error)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn read_clean_frame(input: &mut impl Read) -> Result<CleanRequest, CompileError> {
    let manifest = read_sized_utf8(input, MAX_MANIFEST_BYTES, input_limit)?;
    let manifest: CleanManifest =
        serde_json::from_str(&manifest).map_err(|_| invalid("Invalid image metadata"))?;
    let data = read_sized(input, MAX_RASTER_INPUT_BYTES, input_limit)?;
    expect_end(input, "image request")?;
    Ok(CleanRequest {
        filename: manifest.filename,
        data,
    })
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn read_webp_frame(input: &mut impl Read) -> Result<WebpRequest, CompileError> {
    let manifest = read_sized_utf8(input, MAX_MANIFEST_BYTES, input_limit)?;
    let manifest: WebpManifest =
        serde_json::from_str(&manifest).map_err(|_| invalid("Invalid WebP metadata"))?;
    if !manifest.quality.is_finite() {
        return Err(invalid("WebP quality is not a finite number"));
    }
    let data = read_sized(input, MAX_RASTER_INPUT_BYTES, input_limit)?;
    expect_end(input, "WebP request")?;
    Ok(WebpRequest {
        quality: manifest.quality,
        data,
    })
}

pub(crate) fn read_card_frame(input: &mut impl Read) -> Result<CardInput, CompileError> {
    let manifest = read_sized_utf8(input, MAX_CARD_TEXT_BYTES, input_limit)?;
    let text: CardText =
        serde_json::from_str(&manifest).map_err(|_| invalid("Invalid card metadata"))?;
    let icon = read_card_image(input)?;
    let cover = read_card_image(input)?;
    expect_end(input, "card request")?;
    Ok(CardInput { text, icon, cover })
}

fn read_card_image(input: &mut impl Read) -> Result<Option<Vec<u8>>, CompileError> {
    match read_byte(input)? {
        0 => Ok(None),
        1 => read_sized(input, MAX_STORED_IMAGE_BYTES, input_limit).map(Some),
        _ => Err(invalid("Invalid card image flag")),
    }
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn write_clean_outcome(
    output: &mut impl Write,
    outcome: &CleanOutcome,
) -> Result<(), CompileError> {
    if matches!(outcome, CleanOutcome::Cleaned(image) if image.len() > MAX_STORED_IMAGE_BYTES)
        || matches!(outcome, CleanOutcome::Refused(text) if text.len() > MAX_REFUSAL_BYTES)
    {
        return Err(CompileError::OutputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(CLEAN_RESPONSE_MAGIC).map_err(io_error)?;
    match outcome {
        CleanOutcome::Unchanged => output.write_all(&[0]).map_err(io_error)?,
        CleanOutcome::Cleaned(image) => {
            output.write_all(&[1]).map_err(io_error)?;
            write_sized(&mut output, image)?;
        }
        CleanOutcome::Refused(text) => {
            output.write_all(&[2]).map_err(io_error)?;
            write_message(&mut output, text)?;
        }
    }
    output.flush().map_err(io_error)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn read_clean_outcome(input: &mut impl Read) -> Result<CleanOutcome, CompileError> {
    let mut input = BufReader::with_capacity(IO_BUFFER_BYTES, input);
    read_magic(&mut input, CLEAN_RESPONSE_MAGIC, "image response")?;
    let outcome = match read_byte(&mut input)? {
        0 => CleanOutcome::Unchanged,
        1 => CleanOutcome::Cleaned(read_sized(
            &mut input,
            MAX_STORED_IMAGE_BYTES,
            output_limit,
        )?),
        2 => CleanOutcome::Refused(read_message(&mut input)?),
        _ => return Err(invalid("Invalid image response status")),
    };
    expect_end(&mut input, "image response")?;
    Ok(outcome)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn write_webp_outcome(
    output: &mut impl Write,
    outcome: &WebpOutcome,
) -> Result<(), CompileError> {
    if matches!(outcome, WebpOutcome::Variant(webp) if webp.len() > MAX_RASTER_INPUT_BYTES)
        || matches!(outcome, WebpOutcome::Refused(text) if text.len() > MAX_REFUSAL_BYTES)
    {
        return Err(CompileError::OutputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(WEBP_RESPONSE_MAGIC).map_err(io_error)?;
    match outcome {
        WebpOutcome::NotSmaller => output.write_all(&[0]).map_err(io_error)?,
        WebpOutcome::Variant(webp) => {
            output.write_all(&[1]).map_err(io_error)?;
            write_sized(&mut output, webp)?;
        }
        WebpOutcome::Refused(text) => {
            output.write_all(&[2]).map_err(io_error)?;
            write_message(&mut output, text)?;
        }
    }
    output.flush().map_err(io_error)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn read_webp_outcome(input: &mut impl Read) -> Result<WebpOutcome, CompileError> {
    let mut input = BufReader::with_capacity(IO_BUFFER_BYTES, input);
    read_magic(&mut input, WEBP_RESPONSE_MAGIC, "WebP response")?;
    let outcome = match read_byte(&mut input)? {
        0 => WebpOutcome::NotSmaller,
        1 => WebpOutcome::Variant(read_sized(
            &mut input,
            MAX_RASTER_INPUT_BYTES,
            output_limit,
        )?),
        2 => WebpOutcome::Refused(read_message(&mut input)?),
        _ => return Err(invalid("Invalid WebP response status")),
    };
    expect_end(&mut input, "WebP response")?;
    Ok(outcome)
}

pub(crate) fn write_card_outcome(
    output: &mut impl Write,
    outcome: &CardOutcome,
) -> Result<(), CompileError> {
    let over = match outcome {
        CardOutcome::Drawn { png, warning } => {
            png.len() > MAX_CARD_PNG_BYTES
                || warning
                    .as_ref()
                    .is_some_and(|warning| warning.len() > MAX_REFUSAL_BYTES)
        }
        CardOutcome::Refused(text) => text.len() > MAX_REFUSAL_BYTES,
    };
    if over {
        return Err(CompileError::OutputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(CARD_RESPONSE_MAGIC).map_err(io_error)?;
    match outcome {
        CardOutcome::Drawn { png, warning } => {
            output.write_all(&[1]).map_err(io_error)?;
            write_sized(&mut output, png)?;
            // Length 0 means no warning, so an empty warning is written as none.
            write_message(&mut output, warning.as_deref().unwrap_or(""))?;
        }
        CardOutcome::Refused(text) => {
            output.write_all(&[2]).map_err(io_error)?;
            write_message(&mut output, text)?;
        }
    }
    output.flush().map_err(io_error)
}

pub(crate) fn read_card_outcome(input: &mut impl Read) -> Result<CardOutcome, CompileError> {
    let mut input = BufReader::with_capacity(IO_BUFFER_BYTES, input);
    read_magic(&mut input, CARD_RESPONSE_MAGIC, "card response")?;
    let outcome = match read_byte(&mut input)? {
        1 => {
            let png = read_sized(&mut input, MAX_CARD_PNG_BYTES, output_limit)?;
            let warning = read_message(&mut input)?;
            CardOutcome::Drawn {
                png,
                warning: (!warning.is_empty()).then_some(warning),
            }
        }
        2 => CardOutcome::Refused(read_message(&mut input)?),
        _ => return Err(invalid("Invalid card response status")),
    };
    expect_end(&mut input, "card response")?;
    Ok(outcome)
}

#[cfg(test)]
#[path = "tests/raster_protocol.rs"]
mod tests;
