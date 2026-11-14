//! Numbered alternatives for a taken upload name; nothing here touches storage.

pub(super) fn numbered(filename: &str, n: u32) -> String {
    let (folder, base) = filename
        .rsplit_once('/')
        .map_or((None, filename), |(folder, base)| (Some(folder), base));
    let numbered = match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{n}.{ext}"),
        _ => format!("{base}-{n}"),
    };
    match folder {
        Some(folder) => format!("{folder}/{numbered}"),
        None => numbered,
    }
}

pub(super) fn candidates(filename: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(filename.to_string()).chain((2..=100).map(|n| numbered(filename, n)))
}
