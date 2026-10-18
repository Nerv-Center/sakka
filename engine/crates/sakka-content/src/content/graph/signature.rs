//! Detect changes in graph inputs using stable metadata signatures.

use std::path::Path;

/// Extract `(mtime_nanos, size)` from already-fetched metadata. Size is folded
/// in alongside mtime so a same-timestamp edit (coarse mtime granularity) is
/// still detected — mirrors `template_signature`.
fn stat_tuple(m: &std::fs::Metadata) -> (u64, u64) {
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    (mtime, m.len())
}

/// `(mtime_nanos, size)` for a file by path, or `(0, 0)` if it can't be stat'd.
/// Used for the handful of config files; the content walk uses the cheaper
/// [`std::fs::DirEntry::metadata`] instead (see [`collect_graph_inputs`]).
fn file_stat(path: &Path) -> (u64, u64) {
    std::fs::metadata(path)
        .map(|m| stat_tuple(&m))
        .unwrap_or((0, 0))
}

/// True for the files [`super::ContentGraph::load`] actually reads under `content/`:
/// post bodies (`.typ`) and the per-space / per-category metadata TOMLs.
fn is_graph_input(path: &Path) -> bool {
    if path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        == Some("_pages")
        && path.extension().and_then(|n| n.to_str()) == Some("json")
    {
        return true;
    }
    if path.extension().and_then(|e| e.to_str()) == Some("typ") {
        return true;
    }
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("_space.toml")
            | Some("_category.toml")
            | Some("_portal.json")
            | Some("_navigation.json")
    )
}

/// Collect `(rel_path, mtime, size)` for every graph-input file under `dir`,
/// recursing into subdirectories. `root` anchors the relative path so the
/// signature is independent of the absolute prefix.
fn collect_graph_inputs(root: &Path, dir: &Path, entries: &mut Vec<(String, u64, u64)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        // `file_type()` and `metadata()` on a DirEntry are served from the
        // directory scan on Windows (and cheap on Unix), so this walks + stats
        // every input with no per-file open. Using `path.is_dir()` +
        // `fs::metadata(path)` here would re-open each file twice — which, at
        // hundreds of posts recomputed on every preview, made the signature
        // cost more than the full rebuild it was meant to skip.
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_dir() {
            collect_graph_inputs(root, &path, entries);
        } else if is_graph_input(&path) {
            let (mtime, size) = entry.metadata().map(|m| stat_tuple(&m)).unwrap_or((0, 0));
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            entries.push((rel, mtime, size));
        }
    }
}

/// A signature over every input to [`super::ContentGraph::load`]: each `.typ`,
/// `_space.toml`, and `_category.toml` under `content_dir` (relative path +
/// mtime + size), plus the config files `SiteConfig::load` reads (`sakka.toml`
/// and its `.secrets.toml` overlay under `project_dir`). The config is embedded
/// at the graph's Site node, so a config edit must invalidate too. Any add /
/// remove / edit of any of these changes the hash, so a cached graph is reused
/// only while all of its inputs are untouched. Walking + statting is far cheaper
/// than re-reading and re-parsing every post, which is the cost this avoids on a
/// cache hit.
pub(super) fn content_signature(content_dir: &Path, project_dir: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut entries: Vec<(String, u64, u64)> = Vec::new();

    collect_graph_inputs(content_dir, content_dir, &mut entries);

    // SiteConfig::load reads sakka.toml and overlays .secrets.toml onto it; fold
    // both in. Their bare names never collide with content entries (whose rel
    // paths always carry a directory prefix).
    for name in ["sakka.toml", ".secrets.toml"] {
        let path = project_dir.join(name);
        if path.exists() {
            let (mtime, size) = file_stat(&path);
            entries.push((name.to_string(), mtime, size));
        }
    }

    // Deterministic regardless of directory-walk order.
    entries.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}
