//! Every audit write's result reaches the request that made the change.
//!
//! A row written from a detached task, or whose error is dropped, can be lost
//! while the change it describes stands and the client got a 2xx. The test
//! reads every non-test source file of the engine and its crates and names
//! each audit write whose `Result` does not reach a `?` or a `return` of the
//! function, or the function's tail, and each one inside a `spawn`,
//! `spawn_blocking` or `spawn_local` call whose handle is not awaited and
//! propagated the same way.
//!
//! A result that is the tail of a block, or meets `?` or `return` inside an
//! async block or closure, becomes that block's value, and the block's value
//! must then reach the request. A function whose tail is an audit write is an
//! audit write too, and its callers are checked the same way.
//!
//! Audit writes are `audit::log`, `audit::log_in`, the writers' `.audit(`
//! methods and `audit::Entry::log_in`. The test also refuses an audit write
//! inside a `macro_rules!` body and a `use` that brings `log` or `log_in` in
//! under a bare name or an alias, both of which the scan cannot follow.
//!
//! What a text scan cannot see: a helper that passes an audit error on with `?`
//! and whose caller then drops it, and writes reached through a trait object
//! or a function pointer. The write-after-revocation harness pins which routes
//! write which rows, so a route whose row goes missing that way fails there.
//! A write named in [`ALLOWED`] is exempt, with its reason.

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

/// Functions whose tail is an audit write but whose name is too common to
/// follow to its callers, as `(file, function, why)`. Their callers are
/// checked by the write-after-revocation harness's pinned rows instead.
const TAIL_WRITERS: &[(&str, &str, &str)] = &[
    (
        "crates/sakka-db/src/git_remotes.rs",
        "insert",
        "GitRemoteWrite::insert; the git remote create fixture pins its row",
    ),
    (
        "crates/sakka-db/src/git_remotes.rs",
        "update",
        "GitRemoteWrite::update; the git remote update fixture pins its row",
    ),
];

/// Audit writes that may end without reaching the request, as `(file,
/// function, marker, why)`. An entry matches the writes in that function whose
/// argument list names `marker`, and it must match exactly one.
type Allowed<'a> = (&'a str, &'a str, &'a str, &'a str);
const ALLOWED: &[Allowed] = &[
    (
        "src/serve/crawler_observer.rs",
        "spawn_workers",
        "AUDIT_ACTION",
        "the row is the crawler observation itself: no change and no request \
     waits on it, and a failed insert is counted as a delivery failure",
    ),
    (
        "src/api/media/mod.rs",
        "bulk_delete_owned",
        "MEDIA_DELETE",
        "the error leaves an async block whose result is checked after it: a \
         failed audit insert sets audit_failed and the batch returns that error",
    ),
    (
        "src/api/media/move_ops.rs",
        "bulk_move_owned",
        "MEDIA_MOVE",
        "the error leaves an async block whose result is checked after it: a \
         failed audit insert fails the batch's metadata transaction, which sets \
         db_sync_error, and the batch answers 500",
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Finding {
    Spawned,
    Discarded,
    InMacro,
    Imported,
}

impl Finding {
    fn describe(&self) -> &'static str {
        match self {
            Finding::Spawned => "audit write inside a spawned task that is not awaited",
            Finding::Discarded => "audit write whose error does not reach the request",
            Finding::InMacro => "audit write inside a macro",
            Finding::Imported => "audit write imported under a bare name or alias",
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
    /// The function takes `self`.
    method: bool,
    /// Lines of audit writes inside this `spawn(` call.
    spawned: Vec<usize>,
    /// An async block or closure body: `?` and `return` inside it end the
    /// block, not the function.
    carries: bool,
    /// Inside a `macro_rules!` body.
    in_macro: bool,
    /// The first audit write whose result is this block's value: its line and
    /// argument text.
    owes: Option<(usize, String)>,
    /// A result owed by an `if` block followed by `else`, for the next block
    /// opened here.
    carry: Option<(usize, String)>,
}

impl Frame {
    fn new(delim: u8, callee: String, statement: usize) -> Self {
        Frame {
            delim,
            callee,
            statement,
            test: false,
            audit: None,
            function: None,
            method: false,
            spawned: Vec::new(),
            carries: false,
            in_macro: false,
            owes: None,
            carry: None,
        }
    }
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

/// Does the `(` at `open` in `file` start an audit write, or a call of one
/// of the `wrappers`? A path must not be the tail of a longer name such as
/// `myaudit::log(`, and a wrapper's own `fn` line is not a call.
fn is_audit_call(file: &str, source: &str, open: usize, wrappers: &[Follow]) -> bool {
    let through = &source[..=open];
    let ends_name = |before: &str| before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
    CALLS.iter().any(|call| {
        through
            .strip_suffix(call)
            .is_some_and(|before| call.starts_with('.') || !ends_name(before))
    }) || wrappers.iter().any(|follow| {
        through
            .strip_suffix('(')
            .and_then(|head| head.strip_suffix(follow.name.as_str()))
            .is_some_and(|before| {
                !ends_name(before)
                    && !before.trim_end().ends_with("fn")
                    && match &follow.scope {
                        None => true,
                        Some((module, defined_in)) => {
                            before.ends_with(&format!("{module}::"))
                                || (file == defined_in
                                    && !before.ends_with("::")
                                    && !before.ends_with('.'))
                        }
                    }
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

/// Where the value after the `)` or `}` at `close` goes, through `.await`
/// and the methods in [`TRANSFORMS`]: `Some(b'?')`, `Some(b'}')` for the tail
/// of the enclosing block, `Some(b';')` at the end of its statement, and
/// `None` for anything else.
fn propagated(src: &[u8], close: usize) -> Option<u8> {
    let mut at = close + 1;
    loop {
        at = skip_whitespace(src, at);
        match src.get(at) {
            Some(&byte @ (b'?' | b'}' | b';')) => return Some(byte),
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

/// Does the statement from `statement` to `open` start with `return`?
fn returns(source: &str, statement: usize, open: usize) -> bool {
    let head = strip_trivia(&source[statement.min(open)..open]);
    head.strip_prefix("return")
        .is_some_and(|rest| rest.starts_with(|c: char| !c.is_alphanumeric() && c != '_'))
}

/// Where a result owed by an audit write goes when the expression ending at
/// `close` (a call's `)` or a block's `}`) ends. `stack` holds the frames
/// still open, and the expression's statement starts at `statement`.
enum Handed {
    /// It reaches the request, or a block now owes it.
    On,
    /// It is the tail of this function, which is then an audit write itself.
    Tail(Wrapper),
    /// It is lost.
    Lost,
}

fn hand_on(
    stack: &mut [Frame],
    source: &str,
    close: usize,
    statement: usize,
    open: usize,
    owed: &(usize, String),
) -> Handed {
    let src = source.as_bytes();
    // `?` or `return` leaves the innermost async block or closure, or else
    // the function.
    let leave = |stack: &mut [Frame]| {
        for frame in stack.iter_mut().rev() {
            if frame.carries {
                frame.owes.get_or_insert_with(|| owed.clone());
                return;
            }
            if frame.function.is_some() {
                return;
            }
        }
    };
    match propagated(src, close) {
        Some(b'?') => {
            leave(stack);
            Handed::On
        }
        Some(b';') if returns(source, statement, open) => {
            leave(stack);
            Handed::On
        }
        Some(b'}') => match stack.last_mut() {
            Some(frame) if frame.function.is_some() => Handed::Tail(Wrapper {
                name: frame.function.clone().unwrap_or_default(),
                method: frame.method,
            }),
            Some(frame) if frame.delim == b'{' => {
                frame.owes.get_or_insert_with(|| owed.clone());
                Handed::On
            }
            _ => Handed::Lost,
        },
        None if src[close] == b'}' && ident_after(src, close + 1) == "else" => {
            if let Some(frame) = stack.last_mut() {
                frame.carry.get_or_insert_with(|| owed.clone());
            }
            Handed::On
        }
        // The last argument of a call: the call's result carries it on. For
        // a spawn call the spawn's handle decides.
        None if src.get(skip_whitespace(src, close + 1)) == Some(&b')') => match stack.last_mut() {
            Some(frame) if frame.delim == b'(' => {
                if !SPAWNS.contains(&frame.callee.as_str()) {
                    frame.owes.get_or_insert_with(|| owed.clone());
                }
                Handed::On
            }
            _ => Handed::Lost,
        },
        _ => Handed::Lost,
    }
}

/// Does this `use` item, from after `use` to its `;`, bring `log` or `log_in`
/// of an `audit` module in under a bare name or an alias, or glob it?
fn imports_audit_write(item: &str) -> bool {
    let bare = |name: &str| {
        ["log", "log_in"].iter().any(|write| {
            name.strip_prefix(write)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with("as"))
        })
    };
    let text: String = item.chars().filter(|c| !c.is_whitespace()).collect();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("audit::") {
        let after = &rest[at + "audit::".len()..];
        if after.starts_with('*') {
            return true;
        }
        let found = match after.strip_prefix('{') {
            Some(group) => group[..group.find('}').unwrap_or(group.len())]
                .split(',')
                .any(bare),
            None => bare(after.split([';', ',', '}']).next().unwrap_or("")),
        };
        if found {
            return true;
        }
        rest = after;
    }
    false
}

/// A function whose tail is an audit write.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Wrapper {
    name: String,
    /// It takes `self`, so its calls are `.name(`.
    method: bool,
}

/// How calls of a [`Wrapper`] are recognised.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Follow {
    name: String,
    /// `None`: every call of the name. `Some((module, file))`: calls written
    /// `module::name(`, and bare calls in `file`, where it is defined.
    scope: Option<(String, String)>,
}

/// What [`scan`] found in one file.
struct Scanned {
    found: Vec<Found>,
    /// Functions whose tail is an audit write.
    wrappers: Vec<Wrapper>,
}

/// Every audit write in `source`, or call of one of the `wrappers`, whose
/// result can be lost, with its line and enclosing function, and the
/// functions whose tail is an audit write. Items marked `#[cfg(test)]` are
/// skipped.
fn scan(file: &str, source: &str, wrappers: &[Follow]) -> Scanned {
    let src = source.as_bytes();
    let mut found: Vec<Found> = Vec::new();
    let mut tails: Vec<Wrapper> = Vec::new();
    let mut stack = vec![Frame::new(0, String::new(), 0)];
    // A `#[cfg(test)]` item starts at this depth.
    let mut test_item_pending: Option<usize> = None;
    // A `fn` whose body is the next `{` at this depth.
    let mut function_pending: Option<(String, usize, bool)> = None;
    let mut macro_pending = false;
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
        let in_test = stack.last().is_some_and(|frame| frame.test);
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
                    let method = source[i..].find('(').is_some_and(|at| {
                        let open = i + at;
                        source[open + 1..matching_paren(src, open)]
                            .split(',')
                            .next()
                            .is_some_and(|first| {
                                first
                                    .split_whitespace()
                                    .any(|word| word.trim_start_matches('&') == "self")
                            })
                    });
                    function_pending = Some((name, stack.len(), method));
                }
                i += 2;
                continue;
            }
            b'm' if !after_ident && source[i..].starts_with("macro_rules!") => {
                macro_pending = true;
                i += "macro_rules!".len();
                continue;
            }
            b'u' if !after_ident
                && source[i..].starts_with("use")
                && src.get(i + 3).is_some_and(u8::is_ascii_whitespace) =>
            {
                let end = source[i..].find(';').map_or(src.len(), |at| i + at);
                if !in_test
                    && test_item_pending.is_none()
                    && imports_audit_write(&source[i + 3..end])
                {
                    found.push(Found {
                        line,
                        finding: Finding::Imported,
                        function: enclosing(&stack),
                        args: String::new(),
                    });
                }
                i += 3;
                continue;
            }
            b'(' | b'[' | b'{' => {
                let parent = stack.last().expect("root frame");
                let test = parent.test || (byte == b'{' && test_item_pending.is_some());
                let in_macro = parent.in_macro || macro_pending;
                macro_pending = false;
                let mut frame = Frame::new(
                    byte,
                    if byte == b'(' {
                        ident_before(src, i)
                    } else {
                        String::new()
                    },
                    i + 1,
                );
                if byte == b'{' {
                    test_item_pending = None;
                    if function_pending
                        .as_ref()
                        .is_some_and(|(_, depth, _)| *depth == stack.len())
                        && let Some((name, _, method)) = function_pending.take()
                    {
                        frame.function = Some(name);
                        frame.method = method;
                    }
                    let head = source[..i].trim_end();
                    frame.carries = frame.function.is_none()
                        && (head.ends_with('|')
                            || head.ends_with("async")
                            || head.ends_with("async move"));
                    frame.owes = stack.last_mut().and_then(|parent| parent.carry.take());
                }
                if byte == b'(' && !test && is_audit_call(file, source, i, wrappers) {
                    if in_macro {
                        found.push(Found {
                            line,
                            finding: Finding::InMacro,
                            function: enclosing(&stack),
                            args: String::new(),
                        });
                    } else {
                        let current = stack.last().expect("root frame");
                        frame.audit = Some((line, current.statement, i));
                        if let Some(spawn) = stack.iter_mut().rev().find(|frame| {
                            frame.delim == b'(' && SPAWNS.contains(&frame.callee.as_str())
                        }) {
                            spawn.spawned.push(line);
                        }
                    }
                }
                frame.test = test;
                frame.in_macro = in_macro;
                stack.push(frame);
            }
            b')' | b']' | b'}' => {
                if stack.len() > 1 {
                    let frame = stack.pop().expect("open frame");
                    let statement = stack.last().map_or(0, |parent| parent.statement);
                    let owed = frame
                        .audit
                        .map(|(at, _, open)| (at, source[open + 1..i].to_owned(), open))
                        .or_else(|| frame.owes.clone().map(|(at, args)| (at, args, i)));
                    if let Some((at, args, open)) = owed {
                        let statement = frame.audit.map_or(statement, |(_, start, _)| start);
                        let owed = (at, args);
                        match hand_on(&mut stack, source, i, statement, open, &owed) {
                            Handed::On => {}
                            Handed::Tail(function) => tails.push(function),
                            Handed::Lost => found.push(Found {
                                line: at,
                                finding: Finding::Discarded,
                                function: enclosing(&stack),
                                args: owed.1,
                            }),
                        }
                    }
                    if !frame.spawned.is_empty() {
                        let owed = (frame.spawned[0], String::new());
                        let handed = hand_on(&mut stack, source, i, statement, i, &owed);
                        if matches!(handed, Handed::Lost) {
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
                    .is_some_and(|(_, depth, _)| *depth == stack.len())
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
    tails.sort();
    tails.dedup();
    Scanned {
        found,
        wrappers: tails,
    }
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

/// Modules declared under `#[cfg(test)]` (`#[cfg(test)] mod name;`), as
/// paths without `.rs`: their files hold only test code.
fn test_only_modules(files: &[(String, String)]) -> Vec<String> {
    let mut modules = Vec::new();
    for (shown, source) in files {
        let path = Path::new(shown);
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned());
        let parent = path
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();
        let base = match stem.as_deref() {
            Some("mod" | "lib" | "main") | None => parent,
            Some(stem) => format!("{parent}/{stem}"),
        };
        for (at, _) in source.match_indices("#[cfg(test)]") {
            let item = strip_trivia(&source[at..]);
            let item = item.strip_prefix("pub(crate)").unwrap_or(item).trim_start();
            if let Some(rest) = item.strip_prefix("mod ") {
                let rest = rest.trim_start();
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if rest[name.len()..].trim_start().starts_with(';') {
                    modules.push(format!("{base}/{name}").replace('\\', "/"));
                }
            }
        }
    }
    modules
}

/// Every audit write in `files`, as `(path, source)`, whose result can be
/// lost and that `allowed` does not exempt, and the `allowed` entries and
/// `tail_writers` that match nothing.
fn check(
    files: &[(String, String)],
    allowed: &[Allowed],
    tail_writers: &[(&str, &str, &str)],
) -> (Vec<String>, Vec<String>) {
    // Calls of a function whose tail is an audit write are audit writes too,
    // and such a call can be another function's tail. A name the calls
    // already match needs nothing more. A name only one function has is
    // followed everywhere; a free function's common name is followed through
    // its module path and in its own file; a method with a common name must
    // be in TAIL_WRITERS.
    let defined = |name: &str| {
        files
            .iter()
            .map(|(_, source)| {
                source.matches(&format!("fn {name}(")).count()
                    + source.matches(&format!("fn {name}<")).count()
            })
            .sum::<usize>()
    };
    let mut wrappers: Vec<Follow> = Vec::new();
    let mut unfollowed: Vec<String> = Vec::new();
    let mut listed = vec![false; tail_writers.len()];
    let scanned = loop {
        let scanned: Vec<Scanned> = files
            .iter()
            .map(|(shown, source)| scan(shown, source, &wrappers))
            .collect();
        let mut follow = Vec::new();
        unfollowed.clear();
        listed.fill(false);
        for ((shown, _), scanned) in files.iter().zip(&scanned) {
            for wrapper in &scanned.wrappers {
                let name = &wrapper.name;
                if CALLS.iter().any(|call| call.ends_with(&format!("{name}("))) {
                    continue;
                }
                if defined(name) == 1 {
                    follow.push(Follow {
                        name: name.clone(),
                        scope: None,
                    });
                } else if !wrapper.method {
                    follow.push(Follow {
                        name: name.clone(),
                        scope: Some((module_of(shown), shown.clone())),
                    });
                } else if let Some(entry) = tail_writers
                    .iter()
                    .position(|(path, function, _)| path == shown && function == name)
                {
                    listed[entry] = true;
                } else {
                    unfollowed.push(format!(
                        "{shown} {name}: a method whose tail is an audit write, with a name \
                         the scan cannot follow to its callers"
                    ));
                }
            }
        }
        follow.sort();
        follow.dedup();
        if follow == wrappers {
            break scanned;
        }
        wrappers = follow;
    };
    let mut matched = vec![0usize; allowed.len()];
    let mut lost = unfollowed;
    for ((shown, _), scanned) in files.iter().zip(scanned) {
        for found in scanned.found {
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
        .chain(
            tail_writers
                .iter()
                .zip(listed)
                .filter(|(_, listed)| !listed)
                .map(|((path, function, _), _)| format!("{path} {function}")),
        )
        .collect();
    (lost, stale)
}

/// The module a source file defines: its stem, or its directory's name for a
/// `mod.rs`, `lib.rs` or `main.rs`.
fn module_of(file: &str) -> String {
    let path = Path::new(file);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    if matches!(stem.as_str(), "mod" | "lib" | "main") {
        path.parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or(stem)
    } else {
        stem
    }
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
    let all: Vec<(String, String)> = paths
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
    let test_modules = test_only_modules(&all);
    let files: Vec<(String, String)> = all
        .into_iter()
        .filter(|(shown, _)| {
            !test_modules.iter().any(|module| {
                *shown == format!("{module}.rs") || shown.starts_with(&format!("{module}/"))
            })
        })
        .collect();
    let (lost, stale) = check(&files, ALLOWED, TAIL_WRITERS);
    assert!(
        lost.is_empty(),
        "{} audit writes can be lost while their change stands:\n{}",
        lost.len(),
        lost.join("\n")
    );
    assert!(
        stale.is_empty(),
        "allowed entries and listed tail writers that match nothing: {stale:?}"
    );
}

/// The findings in `files`, as `(path, source)`, as `(line, finding)`,
/// following calls of functions whose tail is an audit write.
fn scan_all(files: &[(&str, &str)]) -> Vec<(usize, Finding)> {
    let owned: Vec<(String, String)> = files
        .iter()
        .map(|(path, source)| (path.to_string(), source.to_string()))
        .collect();
    let (lost, _) = check(&owned, &[], &[]);
    let mut found: Vec<(usize, Finding)> = lost
        .iter()
        .map(|entry| {
            let (place, describe) = entry.split_once(": ").expect("path:line: finding");
            let line = place.rsplit(':').next().unwrap().parse().unwrap();
            let finding = [
                Finding::Spawned,
                Finding::Discarded,
                Finding::InMacro,
                Finding::Imported,
            ]
            .into_iter()
            .find(|finding| finding.describe() == describe)
            .expect("known finding");
            (line, finding)
        })
        .collect();
    found.sort_by_key(|(line, _)| *line);
    found
}

/// The scan's findings in `source`, as `(line, finding)`.
fn findings(source: &str) -> Vec<(usize, Finding)> {
    scan("src/a.rs", source, &[])
        .found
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
fn the_scan_follows_a_result_through_blocks_helpers_macros_and_imports() {
    let call = CALLS[1];
    let path = concat!("audit::", "log");
    let source = format!(
        "fn handler() {{
    let _ = async {{ sakka_db::{call}&p).await }}.await;
    if let Err(e) = async {{ {call}&p).await }}.await {{
        warn(e);
    }}
    let _ = async {{ {call}&p).await?; Ok::<_, E>(()) }}.await;
    let fut = async move {{ {call}&p).await }};
    tokio::spawn(fut);
    let _ = (|| {{ {call}&p) }})();
}}
async fn write_row(p: &Pool) -> Result<(), E> {{
    {call}p).await
}}
fn caller() {{
    if let Err(e) = write_row(&p).await {{ warn(e); }}
}}
macro_rules! record {{
    ($p:expr) => {{ {call}$p).await }};
}}
use sakka_db::{path} as record_row;
use crate::audit::{{self, log_in}};
use sakka_db::audit::*;
"
    );
    assert_eq!(
        scan_all(&[("src/a.rs", &source)]),
        [
            (2, Finding::Discarded),
            (3, Finding::Discarded),
            (6, Finding::Discarded),
            (7, Finding::Discarded),
            (9, Finding::Discarded),
            (15, Finding::Discarded),
            (18, Finding::InMacro),
            (20, Finding::Imported),
            (21, Finding::Imported),
            (22, Finding::Imported),
        ]
    );
}

#[test]
fn the_scan_passes_a_result_that_leaves_its_block_toward_the_request() {
    let call = CALLS[1];
    let source = format!(
        "async fn handler() -> Result<(), E> {{
    let value = async {{ {call}&p).await }}.await?;
    let other = {{ {call}&p).await?; 1 }};
    tokio::spawn(async move {{ {call}&p).await?; Ok(()) }}).await??;
    run(|| async {{ {call}&p).await }}).await?;
    if value {{
        return async {{ {call}&p).await }}.await;
    }}
    if other {{ {call}&p).await }} else if value {{ Ok(()) }} else {{ {call}&p).await }}
}}
async fn write_row(p: &Pool) -> Result<(), E> {{
    {call}p).await
}}
async fn caller() -> Result<(), E> {{
    write_row(&p).await?;
    write_row(&p).await
}}
#[cfg(test)]
fn helper(a: u8, b: u8) -> Result<(), E> {{ let _ = {call}&p).await; }}
"
    );
    assert_eq!(scan_all(&[("src/a.rs", &source)]), []);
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
    let (lost, stale) = check(&[("src/a.rs".to_owned(), source)], &allowed, &[]);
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
    let (lost, _) = check(&[("src/a.rs".to_owned(), twice)], &allowed, &[]);
    assert_eq!(
        lost,
        ["src/a.rs spawn_workers ACTION: the allowed entry matches 2 audit writes, not 1"]
    );
}

#[test]
fn a_method_with_a_common_name_whose_tail_is_an_audit_write_must_be_listed() {
    let call = CALLS[0];
    let writer = format!(
        "impl W {{
    async fn insert(&mut self) -> Result<(), E> {{ {call}&mut self.tx).await }}
}}
"
    );
    let other = "impl M {
    fn insert(&mut self, key: u8) {}
}
"
    .to_owned();
    let files = [
        ("src/w.rs".to_owned(), writer),
        ("src/m.rs".to_owned(), other),
    ];
    let (lost, stale) = check(&files, &[], &[]);
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert!(
        lost[0].starts_with("src/w.rs insert: a method whose tail"),
        "{lost:?}"
    );
    assert!(stale.is_empty(), "{stale:?}");
    let listed = [("src/w.rs", "insert", "why"), ("src/w.rs", "update", "why")];
    let (lost, stale) = check(&files, &[], &listed);
    assert_eq!(
        (lost, stale),
        (Vec::<String>::new(), vec!["src/w.rs update".to_owned()])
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
    let found = scan("src/a.rs", &source, &[]).found;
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
