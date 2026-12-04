//! Versioned, bounded worker frames. Lengths are checked before allocation.

use super::{
    CompileError, CompileRequest, MAX_DIAGNOSTIC_BYTES, MAX_DOCUMENT_BYTES, MAX_HTML_BYTES,
    MAX_MANIFEST_BYTES, MAX_MODULES, MAX_SOURCE_BYTES, MAX_SVG_BYTES, raster,
};
use sakka_content::compiler::virtual_inputs::{
    MAX_DATA_BYTES, MAX_DATA_FILES, VirtualDataFile, valid_virtual_data_path, validate_virtual_data,
};
use sakka_content::source_error::SourceError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{BufReader, BufWriter, Read, Write};

const REQUEST_MAGIC: &[u8; 8] = b"SAKKAC02";
const SVG_REQUEST_MAGIC: &[u8; 8] = b"SAKKAS01";
const SVG_VERDICT_MAGIC: &[u8; 8] = b"SAKKAV01";
// Coalesce short headers and helper modules without copying a complete frame.
// Large payloads pass straight through. This is not a protocol size limit.
pub(super) const IO_BUFFER_BYTES: usize = 8 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    name: String,
    bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DataFile {
    path: String,
    bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    body_bytes: u64,
    modules: Vec<Module>,
    data: Vec<DataFile>,
    labels: String,
    media: String,
}

pub(super) fn invalid(message: &str) -> CompileError {
    CompileError::InvalidInput(message.to_owned())
}

pub(super) fn io_error(error: std::io::Error) -> CompileError {
    CompileError::Protocol(format!("Worker transport failed: {error}"))
}

pub(crate) fn valid_module_name(name: &str) -> bool {
    name.len() > 4
        && name.len() <= 255
        && name.ends_with(".typ")
        && !name.eq_ignore_ascii_case("sakka.typ")
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
        && name != ".typ"
        && !name.starts_with('.')
}

fn validate_manifest(manifest: &Manifest) -> Result<(), CompileError> {
    if manifest.body_bytes > MAX_DOCUMENT_BYTES as u64 {
        return Err(CompileError::InputLimit);
    }
    if manifest.modules.len() > MAX_MODULES || manifest.data.len() > MAX_DATA_FILES {
        return Err(CompileError::InputLimit);
    }
    let mut total = manifest.body_bytes;
    let mut names = HashSet::new();
    for module in &manifest.modules {
        if !valid_module_name(&module.name) || !names.insert(module.name.to_lowercase()) {
            return Err(invalid("Invalid or duplicate compiler module name"));
        }
        total = total
            .checked_add(module.bytes)
            .ok_or(CompileError::InputLimit)?;
        if total > MAX_SOURCE_BYTES as u64 {
            return Err(CompileError::InputLimit);
        }
    }
    let mut data_bytes = 0u64;
    for file in &manifest.data {
        if !valid_virtual_data_path(&file.path) || !names.insert(file.path.to_lowercase()) {
            return Err(invalid("Invalid or duplicate virtual CSV path"));
        }
        data_bytes = data_bytes
            .checked_add(file.bytes)
            .ok_or(CompileError::InputLimit)?;
        total = total
            .checked_add(file.bytes)
            .ok_or(CompileError::InputLimit)?;
        if data_bytes > MAX_DATA_BYTES as u64 || total > MAX_SOURCE_BYTES as u64 {
            return Err(CompileError::InputLimit);
        }
    }
    Ok(())
}

pub(crate) fn validate_request(request: &CompileRequest) -> Result<(), CompileError> {
    request_manifest(request).map(|_| ())
}

fn request_manifest(request: &CompileRequest) -> Result<Vec<u8>, CompileError> {
    // Reject unbounded collections and names before cloning any of them.
    if request.body.len() > MAX_DOCUMENT_BYTES || request.modules.len() > MAX_MODULES {
        return Err(CompileError::InputLimit);
    }
    validate_virtual_data(&request.data).map_err(|error| match error {
        SourceError::Limit => CompileError::InputLimit,
        _ => invalid("Invalid virtual CSV input"),
    })?;
    let mut source_bytes = request.body.len();
    for (name, source) in &request.modules {
        if !valid_module_name(name) {
            return Err(invalid("Invalid compiler module name"));
        }
        source_bytes = source_bytes
            .checked_add(source.len())
            .ok_or(CompileError::InputLimit)?;
        if source_bytes > MAX_SOURCE_BYTES {
            return Err(CompileError::InputLimit);
        }
    }
    // Bound scalar metadata before JSON escaping can expand it.
    if request
        .spoiler_labels_json
        .len()
        .saturating_add(request.media_base.len())
        > MAX_MANIFEST_BYTES
    {
        return Err(CompileError::InputLimit);
    }
    let manifest = Manifest {
        body_bytes: request.body.len() as u64,
        modules: request
            .modules
            .iter()
            .map(|(name, body)| Module {
                name: name.clone(),
                bytes: body.len() as u64,
            })
            .collect(),
        data: request
            .data
            .iter()
            .map(|file| DataFile {
                path: file.path.clone(),
                bytes: file.bytes.len() as u64,
            })
            .collect(),
        labels: request.spoiler_labels_json.clone(),
        media: request.media_base.clone(),
    };
    validate_manifest(&manifest)?;
    let bytes = serde_json::to_vec(&manifest).map_err(|_| invalid("Invalid compiler metadata"))?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(CompileError::InputLimit);
    }
    Ok(bytes)
}

pub(crate) fn write_request(
    output: &mut impl Write,
    request: &CompileRequest,
) -> Result<(), CompileError> {
    let manifest = request_manifest(request)?;
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(REQUEST_MAGIC).map_err(io_error)?;
    output
        .write_all(&(manifest.len() as u64).to_be_bytes())
        .map_err(io_error)?;
    output.write_all(&manifest).map_err(io_error)?;
    output
        .write_all(request.body.as_bytes())
        .map_err(io_error)?;
    for (_, source) in &request.modules {
        output.write_all(source.as_bytes()).map_err(io_error)?;
    }
    for file in &request.data {
        output.write_all(&file.bytes).map_err(io_error)?;
    }
    output.flush().map_err(io_error)
}

pub(super) fn read_utf8(
    input: &mut impl Read,
    length: u64,
    limit: usize,
) -> Result<String, CompileError> {
    let length = usize::try_from(length).map_err(|_| invalid("Frame length overflow"))?;
    if length > limit {
        return Err(invalid("Frame exceeds its size limit"));
    }
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes).map_err(io_error)?;
    String::from_utf8(bytes).map_err(|_| invalid("Compiler frame is not UTF-8"))
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the worker does not answer raster requests yet, so their fields are unread"
    )
)]
pub(crate) enum WorkerRequest {
    Compile(CompileRequest),
    Svg(Vec<u8>),
    #[cfg(any(feature = "serve", test))]
    Clean(raster::CleanRequest),
    #[cfg(any(feature = "serve", test))]
    Webp(raster::WebpRequest),
    Card(raster::CardInput),
}

pub(crate) fn read_worker_request(input: &mut impl Read) -> Result<WorkerRequest, CompileError> {
    let mut input = BufReader::with_capacity(IO_BUFFER_BYTES, input);
    let mut magic = [0; 8];
    input.read_exact(&mut magic).map_err(io_error)?;
    match &magic {
        REQUEST_MAGIC => read_compile_frame(&mut input).map(WorkerRequest::Compile),
        SVG_REQUEST_MAGIC => read_svg_frame(&mut input).map(WorkerRequest::Svg),
        #[cfg(any(feature = "serve", test))]
        raster::CLEAN_REQUEST_MAGIC => {
            raster::read_clean_frame(&mut input).map(WorkerRequest::Clean)
        }
        #[cfg(any(feature = "serve", test))]
        raster::WEBP_REQUEST_MAGIC => raster::read_webp_frame(&mut input).map(WorkerRequest::Webp),
        raster::CARD_REQUEST_MAGIC => raster::read_card_frame(&mut input).map(WorkerRequest::Card),
        _ => Err(invalid("Unsupported worker protocol")),
    }
}

/// The production worker uses [`read_worker_request`]. This stays for fixtures
/// that handle only compile requests.
#[allow(
    dead_code,
    reason = "used only by the protocol tests, the compiler isolation bench and the compiler probe"
)]
pub(crate) fn read_request(input: &mut impl Read) -> Result<CompileRequest, CompileError> {
    match read_worker_request(input)? {
        WorkerRequest::Compile(request) => Ok(request),
        _ => Err(invalid("Unsupported compiler protocol")),
    }
}

fn read_compile_frame(input: &mut impl Read) -> Result<CompileRequest, CompileError> {
    let mut length = [0; 8];
    input.read_exact(&mut length).map_err(io_error)?;
    let manifest = read_utf8(input, u64::from_be_bytes(length), MAX_MANIFEST_BYTES)?;
    let manifest: Manifest =
        serde_json::from_str(&manifest).map_err(|_| invalid("Invalid compiler metadata"))?;
    validate_manifest(&manifest)?;
    let body = read_utf8(input, manifest.body_bytes, MAX_DOCUMENT_BYTES)?;
    let mut modules = Vec::with_capacity(manifest.modules.len());
    for module in manifest.modules {
        let source = read_utf8(input, module.bytes, MAX_SOURCE_BYTES)?;
        modules.push((module.name, source));
    }
    let mut data = Vec::with_capacity(manifest.data.len());
    for file in manifest.data {
        let bytes = read_utf8(input, file.bytes, MAX_DATA_BYTES)?.into_bytes();
        data.push(VirtualDataFile {
            path: file.path,
            bytes,
        });
    }
    let mut extra = [0];
    if input.read(&mut extra).map_err(io_error)? != 0 {
        return Err(invalid("Unexpected data after compiler request"));
    }
    Ok(CompileRequest {
        data,
        body,
        modules,
        spoiler_labels_json: manifest.labels,
        media_base: manifest.media,
    })
}

fn read_svg_frame(input: &mut impl Read) -> Result<Vec<u8>, CompileError> {
    let mut length = [0; 8];
    input.read_exact(&mut length).map_err(io_error)?;
    let length = u64::from_be_bytes(length);
    if length > MAX_SVG_BYTES as u64 {
        return Err(CompileError::InputLimit);
    }
    let mut data = vec![0; length as usize];
    input.read_exact(&mut data).map_err(io_error)?;
    let mut extra = [0];
    if input.read(&mut extra).map_err(io_error)? != 0 {
        return Err(invalid("Unexpected data after SVG request"));
    }
    Ok(data)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn write_svg_request(output: &mut impl Write, data: &[u8]) -> Result<(), CompileError> {
    if data.len() > MAX_SVG_BYTES {
        return Err(CompileError::InputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(SVG_REQUEST_MAGIC).map_err(io_error)?;
    output
        .write_all(&(data.len() as u64).to_be_bytes())
        .map_err(io_error)?;
    output.write_all(data).map_err(io_error)?;
    output.flush().map_err(io_error)
}

pub(crate) fn write_svg_verdict(
    output: &mut impl Write,
    is_static: bool,
) -> Result<(), CompileError> {
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(SVG_VERDICT_MAGIC).map_err(io_error)?;
    output.write_all(&[u8::from(is_static)]).map_err(io_error)?;
    output.flush().map_err(io_error)
}

#[cfg(any(feature = "serve", test))]
pub(crate) fn read_svg_verdict(input: &mut impl Read) -> Result<bool, CompileError> {
    let mut frame = [0; 9];
    input.read_exact(&mut frame).map_err(io_error)?;
    if &frame[..8] != SVG_VERDICT_MAGIC {
        return Err(invalid("Unsupported SVG verdict"));
    }
    let mut extra = [0];
    if input.read(&mut extra).map_err(io_error)? != 0 {
        return Err(invalid("Unexpected data after SVG verdict"));
    }
    match frame[8] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid("Invalid SVG verdict")),
    }
}

#[cfg(test)]
#[path = "tests/protocol.rs"]
mod tests;

pub(crate) fn write_response(
    output: &mut impl Write,
    result: &Result<String, CompileError>,
) -> Result<(), CompileError> {
    let (kind, text, limit) = match result {
        Ok(html) => (0, html.as_str(), MAX_HTML_BYTES),
        Err(CompileError::Source(message)) => (1, message.as_str(), MAX_DIAGNOSTIC_BYTES),
        Err(CompileError::OutputLimit) => (2, "", 0),
        Err(_) => return Err(CompileError::Protocol("Unexpected worker result".into())),
    };
    if text.len() > limit {
        return Err(CompileError::OutputLimit);
    }
    let mut output = BufWriter::with_capacity(IO_BUFFER_BYTES, output);
    output.write_all(b"SAKKAR01").map_err(io_error)?;
    output.write_all(&[kind]).map_err(io_error)?;
    output
        .write_all(&(text.len() as u64).to_be_bytes())
        .map_err(io_error)?;
    output.write_all(text.as_bytes()).map_err(io_error)?;
    output.flush().map_err(io_error)
}

pub(crate) fn read_response(
    input: &mut impl Read,
) -> Result<Result<String, CompileError>, CompileError> {
    let mut input = BufReader::with_capacity(IO_BUFFER_BYTES, input);
    let mut header = [0; 17];
    input.read_exact(&mut header).map_err(io_error)?;
    if &header[..8] != b"SAKKAR01" {
        return Err(invalid("Unsupported compiler response"));
    }
    let limit = match header[8] {
        0 => MAX_HTML_BYTES,
        1 => MAX_DIAGNOSTIC_BYTES,
        2 => 0,
        _ => return Err(invalid("Invalid compiler result type")),
    };
    #[allow(
        clippy::unwrap_in_result,
        reason = "the header is 17 bytes, so bytes 9 to 16 are exactly 8"
    )]
    let length = u64::from_be_bytes(header[9..].try_into().expect("fixed header"));
    if length > limit as u64 {
        return Err(CompileError::OutputLimit);
    }
    let text = read_utf8(&mut input, length, limit)?;
    let mut extra = [0];
    if input.read(&mut extra).map_err(io_error)? != 0 {
        return Err(invalid("Unexpected data after compiler result"));
    }
    Ok(match header[8] {
        0 => Ok(text),
        1 => Err(CompileError::Source(text)),
        _ => Err(CompileError::OutputLimit),
    })
}
