//! One request per process, a document to compile or an SVG to validate, using
//! only the inputs supplied over stdin. This entry has no configuration,
//! database, cache or publication access.

use crate::compiler_process::{CompileError, MAX_DIAGNOSTIC_BYTES, MAX_HTML_BYTES, protocol};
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
        protocol::WorkerRequest::Clean(_) | protocol::WorkerRequest::Webp(_) => {
            return Err(CompileError::InvalidInput(
                "Unsupported worker protocol".into(),
            ));
        }
        protocol::WorkerRequest::Card(_) => {
            return Err(CompileError::InvalidInput(
                "Unsupported worker protocol".into(),
            ));
        }
    };
    let result = sakka_content::compiler::typst_compiler::compile_document(&request)
        .map_err(|error| {
            let mut message = error.to_string();
            if message.len() > MAX_DIAGNOSTIC_BYTES {
                let mut end = MAX_DIAGNOSTIC_BYTES;
                while !message.is_char_boundary(end) {
                    end -= 1;
                }
                message.truncate(end);
            }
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
