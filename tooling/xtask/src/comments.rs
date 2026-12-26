use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::util::{Result, sources_under};

const SCANNED: [&str; 3] = ["apps", "crates", "tooling"];

const MARKERS: [&str; 6] = ["///", "//!", "//", "/**", "/*!", "/*"];

#[derive(Debug, PartialEq)]
struct Comment<'a> {
    first: usize,
    last: usize,
    own_line: bool,
    text: &'a str,
}

fn comments(source: &str) -> Vec<Comment<'_>> {
    let mut found = Vec::new();
    let (mut at, mut line) = (0, 1);
    while at < source.len() {
        let rest = &source[at..];
        let length = if rest.starts_with("//") || rest.starts_with("/*") {
            let length = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else {
                block_length(rest)
            };
            let text = &rest[..length];
            let line_start = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
            found.push(Comment {
                first: line,
                last: line + newlines(text),
                own_line: source[line_start..at].trim().is_empty(),
                text,
            });
            length
        } else {
            token_length(rest)
        };
        line += newlines(&rest[..length]);
        at += length;
    }
    found
}

fn newlines(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

fn block_length(rest: &str) -> usize {
    let (mut depth, mut at) = (0usize, 0);
    while at < rest.len() {
        if rest[at..].starts_with("/*") {
            depth += 1;
            at += 2;
        } else if rest[at..].starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += next_char_length(&rest[at..]);
        }
    }
    rest.len()
}

fn next_char_length(rest: &str) -> usize {
    rest.chars().next().map_or(1, char::len_utf8)
}

fn token_length(rest: &str) -> usize {
    let word = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count();
    let after = &rest[word..];
    let prefix = &rest[..word];
    if matches!(prefix, "r" | "br" | "cr")
        && let Some(length) = raw_string_length(after)
    {
        return word + length;
    }
    if matches!(prefix, "" | "b" | "c") && after.starts_with('"') {
        return word + quoted_length(after);
    }
    if matches!(prefix, "" | "b") && after.starts_with('\'') {
        return word + char_length(after);
    }
    if word > 0 {
        word
    } else {
        next_char_length(rest)
    }
}

fn raw_string_length(after: &str) -> Option<usize> {
    let hashes = after.bytes().take_while(|byte| *byte == b'#').count();
    if after.as_bytes().get(hashes) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", "#".repeat(hashes));
    let body = hashes + 1;
    Some(
        after[body..]
            .find(&close)
            .map_or(after.len(), |found| body + found + close.len()),
    )
}

fn quoted_length(after: &str) -> usize {
    let bytes = after.as_bytes();
    let mut at = 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    after.len()
}

fn char_length(after: &str) -> usize {
    let inner = &after[1..];
    if inner.starts_with('\\') {
        return inner
            .get(2..)
            .and_then(|tail| tail.find('\''))
            .map_or(1, |found| found + 4);
    }
    let width = next_char_length(inner);
    if inner
        .get(width..)
        .is_some_and(|tail| tail.starts_with('\''))
    {
        width + 2
    } else {
        1
    }
}

fn marker(text: &str) -> &'static str {
    MARKERS
        .into_iter()
        .find(|marker| text.starts_with(marker))
        .unwrap_or("//")
}

fn opens_kept_comment(marker: &str, body: &str) -> bool {
    (marker == "//" && (body.starts_with("SAFETY:") || body.starts_with("gpui-lints: allow(")))
        || (marker == "///" && body == "# Safety")
}

pub fn commented_lines(source: &str) -> usize {
    let mut lines = BTreeSet::new();
    let mut kept: Option<(&str, usize)> = None;
    for comment in comments(source) {
        let marker = marker(comment.text);
        let body = comment.text[marker.len()..].trim();
        let continues = comment.own_line
            && kept.is_some_and(|(kept_marker, last)| {
                kept_marker == marker && comment.first == last + 1
            });
        if continues || (comment.own_line && opens_kept_comment(marker, body)) {
            kept = Some((marker, comment.last));
        } else {
            kept = None;
            lines.extend(comment.first..=comment.last);
        }
    }
    lines.len()
}

pub fn sources(repo: &Path) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    for dir in SCANNED {
        sources_under(repo, dir, &mut files)?;
    }
    Ok(files)
}

pub fn counts(files: &[(String, String)]) -> BTreeMap<String, usize> {
    files
        .iter()
        .map(|(path, text)| (path.clone(), commented_lines(text)))
        .filter(|(_, lines)| *lines > 0)
        .collect()
}
