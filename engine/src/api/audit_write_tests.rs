//! Every audit write's result reaches the request that made the change.
//!
//! A row written from a detached task, or whose error is dropped, can be lost
//! while the change it describes stands and the client got a 2xx. The test
//! reads every non-test source file of the engine and its crates and names
//! each audit write whose `Result` does not reach a `?`, a `return`, or the
//! tail of its block, and each one inside a `spawn`, `spawn_blocking` or
//! `spawn_local` call whose handle is not awaited and propagated the same way.
//! Audit writes are `audit::log`, `audit::log_in`, the writers' `.audit(`
//! methods and `audit::Entry::log_in`. A write named in [`ALLOWED`] is exempt,
//! with its reason.

use std::path::{Path, PathBuf};

/// The audit writes, split so this file does not name them whole.
const CALLS: [&str; 4] = [
    concat!("audit::", "log_in("),
    concat!("audit::", "log("),
    concat!(".", "audit("),
    concat!(".", "log_in("),
];

/// Callees whose argument runs detached from the request.
const SPAWNS: [&str; 3] = ["spawn", "spawn_blocking", "spawn_local"];

/// Methods that pass an error on unchanged in kind, so `?` after them still
/// propagates it.
const TRANSFORMS: [&str; 4] = ["map_err", "context", "with_context", "inspect_err"];

/// Audit writes that may end without reaching the request, as `(file,
/// function, marker, why)`. An entry matches the writes in that function whose
/// argument list names `marker`, and it must match exactly one.
type Allowed<'a> = (&'a str, &'a str, &'a str, &'a str);
const ALLOWED: &[Allowed] = &[(
    "src/serve/crawler_observer.rs",
    "spawn_workers",
    "AUDIT_ACTION",
    "the row is the crawler observation itself: no change and no request \
     waits on it, and a failed insert is counted as a delivery failure",
)];

#[derive(Debug, PartialEq, Eq)]
enum Finding {
    Spawned,
    Discarded,
}

impl Finding {
    fn describe(&self) -> &'static str {
        match self {
            Finding::Spawned => "audit write inside a spawned task that is not awaited",
            Finding::Discarded => "audit write whose error does not reach the request",
        }
    }
}

/// One finding: its 1-based line, kind and enclosing function.
#[derive(Debug)]
struct Found {
    line: usize,
    finding: Finding,
    function: String,
    /// The text of the call's argument list.
    args: String,
}

/// One open `(`, `[` or `{`.
struct Frame {
    delim: u8,
    /// The identifier right before a `(`, such as `spawn`.
    callee: String,
    /// Where the current statement inside this frame starts.
    statement: usize,
    /// The frame belongs to an item marked `#[cfg(test)]`.
    test: bool,
    /// The `(` of an audit call: its line, where its statement starts, and
    /// its index.
    audit: Option<(usize, usize, usize)>,
    /// The body of this function.
    function: Option<String>,
    /// Lines of audit writes inside this `spawn(` call.
    spawned: Vec<usize>,
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The identifier that ends right before `end`, skipping whitespace.
fn ident_before(src: &[u8], end: usize) -> String {
    let mut stop = end;
    while stop > 0 && src[stop - 1].is_ascii_whitespace() {
        stop -= 1;
    }
    let mut start = stop;
    while start > 0 && is_ident(src[start - 1]) {
        start -= 1;
    }
    String::from_utf8_lossy(&src[start..stop]).into_owned()
}

/// The identifier that starts at or after `at`, skipping whitespace.
fn ident_after(src: &[u8], at: usize) -> String {
    let mut start = at;
    while start < src.len() && src[start].is_ascii_whitespace() {
        start += 1;
    }
    let mut stop = start;
    while stop < src.len() && is_ident(src[stop]) {
        stop += 1;
    }
    String::from_utf8_lossy(&src[start..stop]).into_owned()
}

/// The index just past a string literal that starts with the `"` at `at`.
fn skip_string(src: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while i < src.len() {
        match src[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    src.len()
}

/// The index just past a raw string `r#"..."#` that starts with the `r` at
/// `at`, or `None` when `at` does not start one.
fn skip_raw_string(src: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    let mut hashes = 0;
    while i < src.len() && src[i] == b'#' {
        hashes += 1;
        i += 1;
    }
    if src.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < src.len() {
        if src[i] == b'"'
            && src[i + 1..]
                .iter()
                .take(hashes)
                .filter(|b| **b == b'#')
                .count()
                == hashes
        {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    Some(src.len())
}

/// The index just past a char literal at `at`, or `None` for a lifetime.
fn skip_char(source: &str, at: usize) -> Option<usize> {
    let src = source.as_bytes();
    if src.get(at + 1) == Some(&b'\\') {
        let mut i = at + 2;
        while i < src.len() && src[i] != b'\'' {
            i += 1;
        }
        return Some(i + 1);
    }
    let width = source[at + 1..].chars().next()?.len_utf8();
    (src.get(at + 1 + width) == Some(&b'\'')).then_some(at + 2 + width)
}

/// Does the `(` at `open` start an audit write? A path must not be the tail
/// of a longer name such as `myaudit::log(`.
fn is_audit_call(source: &str, open: usize) -> bool {
    let through = &source[..=open];
    CALLS.iter().any(|call| {
        through.strip_suffix(call).is_some_and(|before| {
            call.starts_with('.') || !before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    })
}

/// The index of the `)` that closes the `(` at `open`, or the end.
fn matching_paren(src: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    let mut i = open;
    while i < src.len() {
        match src[i] {
            b'"' => {
                i = skip_string(src, i);
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    src.len()
}

fn skip_whitespace(src: &[u8], mut at: usize) -> usize {
    while at < src.len() && src[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// After the `)` at `close`, does the value reach a `?` or the tail of its
/// block, through `.await` and the methods in [`TRANSFORMS`]? `Some(true)`
/// when it does, `Some(false)` when it ends its statement, `None` otherwise.
fn propagated(src: &[u8], close: usize) -> Option<bool> {
    let mut at = close + 1;
    loop {
        at = skip_whitespace(src, at);
        match src.get(at) {
            Some(b'?' | b'}') => return Some(true),
            Some(b';') => return Some(false),
            Some(b'.') => {
                let name = ident_after(src, at + 1);
                if name == "await" {
                    at += 1 + "await".len();
                    continue;
                }
                let open = skip_whitespace(src, at + 1 + name.len());
                if TRANSFORMS.contains(&name.as_str()) && src.get(open) == Some(&b'(') {
                    at = matching_paren(src, open) + 1;
                    continue;
                }
                return None;
            }
            _ => return None,
        }
    }
}

/// `text` without leading whitespace, comments and attributes.
fn strip_trivia(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        if let Some(rest) = text.strip_prefix("//") {
            text = rest.split_once('\n').map_or("", |(_, rest)| rest);
        } else if let Some(rest) = text.strip_prefix("/*") {
            text = rest.split_once("*/").map_or("", |(_, rest)| rest);
        } else if text.starts_with("#[") {
            let end = matching_bracket(text.as_bytes(), 1);
            text = &text[(end + 1).min(text.len())..];
        } else {
            return text;
        }
    }
}

/// The index of the `]` that closes the `[` at `open`, or the end.
fn matching_bracket(src: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, byte) in src.iter().enumerate().skip(open) {
        match byte {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    src.len()
}

/// Does the audit write whose `(` is at `open`, in a statement starting at
/// `statement`, hand its result to the request?
fn reaches_request(source: &str, open: usize, close: usize, statement: usize) -> bool {
    match propagated(source.as_bytes(), close) {
        Some(true) => true,
        Some(false) => {
            let head = strip_trivia(&source[statement.min(open)..open]);
            head.strip_prefix("return")
                .is_some_and(|rest| rest.starts_with(|c: char| !c.is_alphanumeric() && c != '_'))
        }
        None => false,
    }
}

/// Every audit write in `source` whose result can be lost, with its line and
/// enclosing function. Items marked `#[cfg(test)]` are skipped.
fn scan(source: &str) -> Vec<Found> {
    let src = source.as_bytes();
    let mut found: Vec<Found> = Vec::new();
    let mut stack = vec![Frame {
        delim: 0,
        callee: String::new(),
        statement: 0,
        test: false,
        audit: None,
        function: None,
        spawned: Vec::new(),
    }];
    // A `#[cfg(test)]` item starts at this depth.
    let mut test_item_pending: Option<usize> = None;
    // A `fn` whose body is the next `{` at this depth.
    let mut function_pending: Option<(String, usize)> = None;
    let mut line = 1;
    let mut i = 0;
    let enclosing = |stack: &[Frame]| {
        stack
            .iter()
            .rev()
            .find_map(|frame| frame.function.clone())
            .unwrap_or_default()
    };
    while i < src.len() {
        let byte = src[i];
        let next = src.get(i + 1).copied();
        let after_ident = i > 0 && is_ident(src[i - 1]);
        match byte {
            b'\n' => {
                line += 1;
                i += 1;
                continue;
            }
            b'/' if next == Some(b'/') => {
                while i < src.len() && src[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if next == Some(b'*') => {
                let end = source[i + 2..]
                    .find("*/")
                    .map_or(src.len(), |at| i + 4 + at);
                line += source[i..end].matches('\n').count();
                i = end;
                continue;
            }
            b'"' => {
                let end = skip_string(src, i);
                line += source[i..end].matches('\n').count();
                i = end;
                continue;
            }
            b'r' if !after_ident && matches!(next, Some(b'"' | b'#')) => {
                if let Some(end) = skip_raw_string(src, i) {
                    line += source[i..end].matches('\n').count();
                    i = end;
                    continue;
                }
            }
            b'\'' => {
                if let Some(end) = skip_char(source, i) {
                    i = end;
                    continue;
                }
            }
            b'#' if source[i..].starts_with("#[cfg(test)]") => {
                test_item_pending = Some(stack.len());
                i += "#[cfg(test)]".len();
                continue;
            }
            b'f' if !after_ident
                && source[i..].starts_with("fn")
                && src.get(i + 2).is_some_and(u8::is_ascii_whitespace) =>
            {
                let name = ident_after(src, i + 2);
                if !name.is_empty() {
                    function_pending = Some((name, stack.len()));
                }
                i += 2;
                continue;
            }
            b'(' | b'[' | b'{' => {
                let parent_test = stack.last().is_some_and(|frame| frame.test);
                let test = parent_test || (byte == b'{' && test_item_pending.is_some());
                let mut function = None;
                if byte == b'{' {
                    test_item_pending = None;
                    if function_pending
                        .as_ref()
                        .is_some_and(|(_, depth)| *depth == stack.len())
                    {
                        function = function_pending.take().map(|(name, _)| name);
                    }
                }
                let audit = (byte == b'(' && !test && is_audit_call(source, i)).then(|| {
                    let current = stack.last().expect("root frame");
                    (line, current.statement, i)
                });
                if let Some((at, _, _)) = audit
                    && let Some(spawn) = stack.iter_mut().rev().find(|frame| {
                        frame.delim == b'(' && SPAWNS.contains(&frame.callee.as_str())
                    })
                {
                    spawn.spawned.push(at);
                }
                stack.push(Frame {
                    delim: byte,
                    callee: if byte == b'(' {
                        ident_before(src, i)
                    } else {
                        String::new()
                    },
                    statement: i + 1,
                    test,
                    audit,
                    function,
                    spawned: Vec::new(),
                });
            }
            b')' | b']' | b'}' => {
                if stack.len() > 1 {
                    let frame = stack.pop().expect("open frame");
                    if let Some((at, statement, open)) = frame.audit
                        && !reaches_request(source, open, i, statement)
                    {
                        found.push(Found {
                            line: at,
                            finding: Finding::Discarded,
                            function: enclosing(&stack),
                            args: source[open + 1..i].to_owned(),
                        });
                    }
                    if !frame.spawned.is_empty() && propagated(src, i) != Some(true) {
                        for at in frame.spawned {
                            let args = found
                                .iter()
                                .find(|f| f.line == at)
                                .map(|f| f.args.clone())
                                .unwrap_or_default();
                            found.retain(|f| f.line != at);
                            found.push(Found {
                                line: at,
                                finding: Finding::Spawned,
                                function: enclosing(&stack),
                                args,
                            });
                        }
                    }
                }
                if byte == b'}' {
                    test_item_pending = None;
                    if let Some(parent) = stack.last_mut() {
                        parent.statement = i + 1;
                    }
                }
            }
            b';' => {
                test_item_pending = None;
                if function_pending
                    .as_ref()
                    .is_some_and(|(_, depth)| *depth == stack.len())
                {
                    function_pending = None;
                }
                if let Some(frame) = stack.last_mut() {
                    frame.statement = i + 1;
                }
            }
            // A comma ends a test-only field or variant. In a `fn` signature
            // (generics, return type, `where`) it ends neither the item nor
            // the signature.
            b',' if function_pending.is_none() && test_item_pending == Some(stack.len()) => {
                test_item_pending = None;
            }
            _ => {}
        }
        i += 1;
    }
    found.sort_by_key(|f| f.line);
    found
}

/// A file or directory that holds only test code, by its name.
fn is_test_path(path: &Path) -> bool {
    path.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        let stem = name.strip_suffix(".rs").unwrap_or(&name);
        stem == "tests"
            || stem == "test_support"
            || stem.ends_with("_tests")
            || stem.ends_with("_test")
            || stem.starts_with("tests_")
    })
}

/// Every `.rs` file under `root` that is not test code by its path.
fn sources(root: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).expect("source directory") {
        let path = entry.expect("source entry").path();
        let relative = path.strip_prefix(root).unwrap_or(&path);
        if is_test_path(relative) {
            continue;
        }
        if path.is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Every audit write in `files`, as `(path, source)`, whose result can be
/// lost and that `allowed` does not exempt, and the allowed entries that
/// match no write.
fn check(files: &[(String, String)], allowed: &[Allowed]) -> (Vec<String>, Vec<String>) {
    let mut matched = vec![0usize; allowed.len()];
    let mut lost = Vec::new();
    for (shown, source) in files {
        for found in scan(source) {
            if let Some(entry) = allowed.iter().position(|(path, function, marker, _)| {
                path == shown && *function == found.function && names(&found.args, marker)
            }) {
                matched[entry] += 1;
                continue;
            }
            lost.push(format!(
                "{shown}:{}: {}",
                found.line,
                found.finding.describe()
            ));
        }
    }
    for ((path, function, marker, _), count) in allowed.iter().zip(&matched) {
        if *count > 1 {
            lost.push(format!(
                "{path} {function} {marker}: the allowed entry matches {count} audit writes, not 1"
            ));
        }
    }
    lost.sort();
    let stale = allowed
        .iter()
        .zip(matched)
        .filter(|(_, count)| *count == 0)
        .map(|((path, function, marker, _), _)| format!("{path} {function} {marker}"))
        .collect();
    (lost, stale)
}

/// Does `text` name `word` as a whole identifier?
fn names(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

#[test]
fn no_audit_write_can_be_lost() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut roots = vec![engine.join("src")];
    for entry in std::fs::read_dir(engine.join("crates")).expect("crates directory") {
        let src = entry.expect("crate entry").path().join("src");
        if src.is_dir() {
            roots.push(src);
        }
    }
    let mut paths = Vec::new();
    for root in &roots {
        sources(root, &mut paths);
    }
    let files: Vec<(String, String)> = paths
        .iter()
        .map(|file| {
            let shown = file
                .strip_prefix(engine)
                .unwrap_or(file)
                .display()
                .to_string()
                .replace('\\', "/");
            (shown, std::fs::read_to_string(file).expect("source file"))
        })
        .collect();
    let (lost, stale) = check(&files, ALLOWED);
    assert!(
        lost.is_empty(),
        "{} audit writes can be lost while their change stands:\n{}",
        lost.len(),
        lost.join("\n")
    );
    assert!(
        stale.is_empty(),
        "allowed entries that match no audit write: {stale:?}"
    );
}

/// The scan's findings in `source`, as `(line, finding)`.
fn findings(source: &str) -> Vec<(usize, Finding)> {
    scan(source)
        .into_iter()
        .map(|found| (found.line, found.finding))
        .collect()
}

#[test]
fn the_scan_names_audit_writes_whose_error_is_lost() {
    let call = CALLS[1];
    let source = format!(
        "fn handler() {{
    tokio::spawn(async move {{
        sakka_db::{call}&pool, None).await.unwrap();
    }});
    let _ = sakka_db::{call}&pool, None).await;
    let _ignored = {call}&pool).await;
    sakka_db::{call}&pool).await.ok();
    tokio::task::spawn_blocking(move || {call}&pool));
    if let Err(error) = sakka_db::{call}&pool).await {{
        tracing::warn!(%error, \"lost\");
    }}
    match {call}&pool).await {{
        Ok(()) => {{}}
        Err(_) => {{}}
    }}
    {call}&pool).await.unwrap_or_default();
    drop({call}&pool).await);
    {call}&pool).await.map_err(|e| e).ok();
    // A comment before the binding.
    let _ = {call}&pool).await;
    #[allow(unused)]
    let _ = {call}&pool).await;
    writer.audit(\"x\", None).await.ok();
}}
"
    );
    assert_eq!(
        findings(&source),
        [
            (3, Finding::Spawned),
            (5, Finding::Discarded),
            (6, Finding::Discarded),
            (7, Finding::Discarded),
            (8, Finding::Spawned),
            (9, Finding::Discarded),
            (12, Finding::Discarded),
            (16, Finding::Discarded),
            (17, Finding::Discarded),
            (18, Finding::Discarded),
            (20, Finding::Discarded),
            (22, Finding::Discarded),
            (23, Finding::Discarded),
        ]
    );
}

#[test]
fn the_scan_passes_audit_writes_whose_error_reaches_the_request() {
    let call = CALLS[1];
    let call_in = CALLS[0];
    let source = format!(
        "fn handler() -> Result<()> {{
    sakka_db::{call}&pool).await?;
    sakka_db::{call_in}&mut tx, None).await?;
    {call}&pool).await.map_err(ApiError::from)?;
    {call_in}&mut tx).await.inspect_err(|_| failed = true)?;
    writer
        .audit(\"x\", None)
        .await?;
    tokio::spawn(async move {{ {call}&pool).await }}).await??;
    tokio::spawn(async move {{ {call}&pool).await }})
        .await
        .map_err(|e| e)??;
    let text = \"tokio::spawn({call}x))\";
    // let _ = {call}&pool).await;
    myaudit::log(&pool).await;
    if done {{
        // The answer.
        return {call}&pool).await;
    }}
    {call}&pool).await
}}
#[cfg(test)]
mod tests {{
    fn t() {{ let _ = {call}&pool).await; }}
}}
"
    );
    assert_eq!(findings(&source), []);
}

#[test]
fn an_allowed_entry_exempts_only_the_call_it_names() {
    let call = CALLS[1];
    let source = format!(
        "fn spawn_workers() {{
    if let Err(e) = {call}&p, ACTION).await {{ warn(e); }}
    if let Err(e) = {call}&p, OTHER).await {{ warn(e); }}
}}
"
    );
    let allowed = [("src/a.rs", "spawn_workers", "ACTION", "why")];
    let (lost, stale) = check(&[("src/a.rs".to_owned(), source)], &allowed);
    assert_eq!(
        (lost, stale),
        (
            vec!["src/a.rs:3: audit write whose error does not reach the request".to_owned()],
            Vec::<String>::new()
        )
    );
    let twice = format!(
        "fn spawn_workers() {{
    if let Err(e) = {call}&p, ACTION).await {{ warn(e); }}
    if let Err(e) = {call}&p, ACTION).await {{ warn(e); }}
}}
"
    );
    let (lost, _) = check(&[("src/a.rs".to_owned(), twice)], &allowed);
    assert_eq!(
        lost,
        ["src/a.rs spawn_workers ACTION: the allowed entry matches 2 audit writes, not 1"]
    );
}

#[test]
fn a_test_only_field_does_not_hide_the_next_item() {
    let call = CALLS[1];
    let source = format!(
        "struct S {{
    #[cfg(test)]
    x: u8,
    y: u8,
}}
fn h() {{ let _ = {call}&p).await; }}
enum E {{ #[cfg(test)] A, B }}
fn g() {{ let _ = {call}&p).await; }}
"
    );
    assert_eq!(
        findings(&source),
        [(6, Finding::Discarded), (8, Finding::Discarded)]
    );
}

#[test]
fn a_test_only_function_with_commas_in_its_signature_is_skipped() {
    let call = CALLS[1];
    let source = format!(
        "#[cfg(test)]
fn helper(a: u8, b: u8) -> Result<(), E> {{ let _ = {call}&p).await; }}
impl W {{
    #[cfg(test)]
    fn other<A, B>(a: A) where A: X, B: Y {{ let _ = {call}&p).await; }}
    fn next(&self) {{ let _ = {call}&p).await; }}
}}
"
    );
    assert_eq!(findings(&source), [(6, Finding::Discarded)]);
}

#[test]
fn findings_name_their_function() {
    let call = CALLS[1];
    let source = format!(
        "impl W {{
    pub async fn spawn_workers(&self) {{
        tokio::spawn(async move {{
            if let Err(e) = {call}&p).await {{ warn(e); }}
        }});
    }}
}}
"
    );
    let found = scan(&source);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].function, "spawn_workers");
}

#[test]
fn test_paths_are_skipped_by_name() {
    for path in [
        "api/tests.rs",
        "api/auth/lifetime_tests.rs",
        "api/private_space_authority_tests/administration.rs",
        "api/rbac_http_test/admin_controls.rs",
        "test_support.rs",
    ] {
        assert!(is_test_path(Path::new(path)), "{path}");
    }
    for path in ["api/auth.rs", "api/testing_tools.rs", "api/latest.rs"] {
        assert!(!is_test_path(Path::new(path)), "{path}");
    }
}
