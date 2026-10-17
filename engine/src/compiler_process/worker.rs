//! One document per process, using only the virtual inputs supplied over stdin.
//! This entry has no configuration, database, cache or publication access.

use crate::compiler_process::{CompileError, MAX_DIAGNOSTIC_BYTES, MAX_HTML_BYTES, protocol};
use std::ffi::OsString;
use std::io::{Read, Write};

pub(crate) const WORKER_ARGUMENT: &str = "--sakka-compiler-worker-v1";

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
    let request = protocol::read_request(&mut input)?;
    let result = sakka_content::compiler::typst_compiler::compile_typst(
        &request.body,
        &request.modules,
        &request.spoiler_labels_json,
        &request.media_base,
    )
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
