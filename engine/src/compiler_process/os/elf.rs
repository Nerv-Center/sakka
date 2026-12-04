//! Reads ELF dependency metadata without executing the image or its libraries.
//! Only exact files in standard loader locations become runtime read grants.

use crate::compiler_process::CompileError;
use std::collections::{BTreeSet, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

fn invalid() -> CompileError {
    CompileError::IsolationUnavailable("Unsupported or invalid compiler runtime image".into())
}
fn read_at(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>, CompileError> {
    if length > 1024 * 1024 || offset.checked_add(length as u64).is_none() {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(offset)).map_err(|_| invalid())?;
    let mut data = vec![0; length];
    file.read_exact(&mut data).map_err(|_| invalid())?;
    Ok(data)
}
fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().expect("ELF field"))
}
fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().expect("ELF field"))
}
fn u64_at(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset + 8].try_into().expect("ELF field"))
}
fn string(data: &[u8]) -> Result<String, CompileError> {
    let end = data
        .iter()
        .position(|&byte| byte == 0)
        .ok_or_else(invalid)?;
    String::from_utf8(data[..end].to_vec()).map_err(|_| invalid())
}

struct Metadata {
    interpreter: Option<PathBuf>,
    needed: Vec<String>,
}

fn inspect(path: &Path) -> Result<Metadata, CompileError> {
    let mut file = File::open(path).map_err(|_| invalid())?;
    let header = read_at(&mut file, 0, 64)?;
    if &header[..6] != b"\x7fELF\x02\x01" || u16_at(&header, 54) != 56 {
        return Err(invalid());
    }
    let count = u16_at(&header, 56) as usize;
    if count > 1024 {
        return Err(invalid());
    }
    let table = read_at(&mut file, u64_at(&header, 32), count * 56)?;
    let mut interpreter = None;
    let mut dynamic = None;
    let mut loads = Vec::new();
    for segment in table.as_chunks::<56>().0 {
        let offset = u64_at(segment, 8);
        let size = u64_at(segment, 32);
        match u32_at(segment, 0) {
            1 => loads.push((u64_at(segment, 16), offset, size)),
            2 => dynamic = Some((offset, size)),
            3 => {
                if size > 4096 {
                    return Err(invalid());
                }
                interpreter = Some(PathBuf::from(string(&read_at(
                    &mut file,
                    offset,
                    size as usize,
                )?)?));
            }
            _ => {}
        }
    }
    let Some((offset, size)) = dynamic else {
        return Ok(Metadata {
            interpreter,
            needed: Vec::new(),
        });
    };
    let entries = read_at(
        &mut file,
        offset,
        usize::try_from(size).map_err(|_| invalid())?,
    )?;
    let mut names = Vec::new();
    let (mut strings, mut string_size) = (None, 0);
    for entry in entries.as_chunks::<16>().0 {
        let value = u64_at(entry, 8);
        match u64_at(entry, 0) {
            0 => break,
            1 => names.push(value),
            5 => strings = Some(value),
            10 => string_size = value,
            _ => {}
        }
    }
    if names.is_empty() {
        return Ok(Metadata {
            interpreter,
            needed: Vec::new(),
        });
    }
    if names.len() > 64 || string_size > 1024 * 1024 {
        return Err(invalid());
    }
    let address = strings.ok_or_else(invalid)?;
    let offset = loads
        .iter()
        .find_map(|&(start, offset, size)| {
            let delta = address.checked_sub(start)?;
            if delta.checked_add(string_size)? > size {
                return None;
            }
            offset.checked_add(delta)
        })
        .ok_or_else(invalid)?;
    let strings = read_at(&mut file, offset, string_size as usize)?;
    let mut needed = Vec::new();
    for index in names {
        let index = usize::try_from(index).map_err(|_| invalid())?;
        let name = string(strings.get(index..).ok_or_else(invalid)?)?;
        if name.is_empty()
            || name.len() > 255
            || name.contains('/')
            || name.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        needed.push(name);
    }
    Ok(Metadata {
        interpreter,
        needed,
    })
}

fn runtime_directories(interpreter: Option<&Path>) -> Result<Vec<PathBuf>, CompileError> {
    let mut directories = vec![
        PathBuf::from("/lib"),
        PathBuf::from("/usr/lib"),
        PathBuf::from("/lib64"),
        PathBuf::from("/usr/lib64"),
    ];
    if let Some(loader) = interpreter {
        if !directories
            .iter()
            .any(|directory| loader.starts_with(directory))
        {
            return Err(invalid());
        }
        directories.insert(0, loader.parent().ok_or_else(invalid)?.to_owned());
    }
    Ok(directories)
}

pub(super) fn runtime_images(
    image: &Path,
) -> Result<(BTreeSet<PathBuf>, Option<PathBuf>), CompileError> {
    let metadata = inspect(image)?;
    let interpreter = metadata
        .interpreter
        .map(|path| path.canonicalize().map_err(|_| invalid()))
        .transpose()?;
    let directories = runtime_directories(interpreter.as_deref())?;
    let mut pending = VecDeque::from(metadata.needed);
    let mut images = BTreeSet::new();
    if let Some(loader) = &interpreter {
        images.insert(loader.clone());
    }
    while let Some(name) = pending.pop_front() {
        let path = directories
            .iter()
            .map(|directory| directory.join(&name))
            .find(|path| path.is_file())
            .ok_or_else(|| {
                CompileError::IsolationUnavailable(format!(
                    "Compiler runtime library is unavailable: {name}"
                ))
            })?
            .canonicalize()
            .map_err(|_| invalid())?;
        if images.insert(path.clone()) {
            if images.len() > 64 {
                return Err(invalid());
            }
            pending.extend(inspect(&path)?.needed);
        }
    }
    Ok((images, interpreter))
}

#[cfg(test)]
#[path = "elf_tests.rs"]
mod tests;
