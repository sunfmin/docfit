//! Edits `docfit.toml`'s text, every line it does not change kept as
//! written, comments and order included: a line added under `[documents]`,
//! globs added to `ignore`, a key taken out. Each refuses a config that
//! writes what it edits in a shape it does not read. Pure: the text arrives
//! and leaves as a string.

use crate::documents::{CONFIG, IGNORE, Refusal, TABLE};
use crate::kind::Kind;
use std::collections::BTreeMap;

/// `text` with a line under `[documents]` for each glob of `added`, after its last.
pub(crate) fn register_more(
    text: &str,
    added: &BTreeMap<String, Kind>,
) -> Result<String, Vec<Refusal>> {
    let mut lines: Vec<&str> = text.lines().collect();
    let header = format!("[{TABLE}]");
    let Some(at) = lines
        .iter()
        .position(|l| l.split('#').next().unwrap_or("").trim() == header)
    else {
        return Err(vec![Refusal {
            fault: format!("{CONFIG} has `{TABLE}` but not as a `{header}` table header"),
            fix: format!("write `{TABLE}` in {CONFIG} as a `{header}` table, a line per glob"),
        }]);
    };
    let mut end = lines[at + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |n| at + 1 + n);
    while end > at + 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let new: Vec<String> = added
        .iter()
        .map(|(glob, kind)| format!("{} = \"{}\"", toml::Value::from(glob.as_str()), kind.name()))
        .collect();
    lines.splice(end..end, new.iter().map(String::as_str));
    Ok(lines.join("\n") + "\n")
}

/// `text` with `globs` added to its `ignore`: the list written again, on one
/// line, where it was; or, without one, a line before the first table (and
/// the comments just above it).
pub(crate) fn ignore_more<'a>(
    text: &str,
    globs: impl Iterator<Item = &'a String>,
) -> Result<String, Vec<Refusal>> {
    let table: toml::Table = text.parse().expect("read by config");
    let mut all: Vec<toml::Value> = match table.get(IGNORE) {
        Some(toml::Value::Array(had)) => had.clone(),
        _ => Vec::new(),
    };
    all.extend(globs.map(|g| toml::Value::from(g.as_str())));
    let line = format!("{IGNORE} = {}", toml::Value::Array(all));
    let mut lines: Vec<&str> = text.lines().collect();
    let header = |l: &&str| l.trim_start().starts_with('[');
    let (at, new) = if table.contains_key(IGNORE) {
        let span = key_lines(&lines, IGNORE).map_err(|r| vec![r])?;
        (span, vec![line.as_str()])
    } else {
        let mut at = lines.iter().position(header).unwrap_or(0);
        while at > 0 && lines[at - 1].trim_start().starts_with('#') {
            at -= 1;
        }
        (at..at, vec![line.as_str(), ""])
    };
    lines.splice(at, new);
    Ok(lines.join("\n") + "\n")
}

/// The lines of `lines` that write `key`, a line `<key> = ...` before the
/// first table and the lines its value runs on to; refused when it is not
/// written so.
fn key_lines(lines: &[&str], key: &str) -> Result<std::ops::Range<usize>, Refusal> {
    let header = |l: &&str| l.trim_start().starts_with('[');
    let at = |l: &&str| {
        l.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    let start = lines.iter().take_while(|l| !header(l)).position(at);
    let end = start.and_then(|start| {
        (start + 1..=lines.len()).find(|&end| {
            lines[start..end]
                .join("\n")
                .parse::<toml::Table>()
                .is_ok_and(|t| t.contains_key(key))
        })
    });
    match (start, end) {
        (Some(start), Some(end)) => Ok(start..end),
        _ => Err(Refusal {
            fault: format!(
                "{CONFIG} has `{key}` but not as a line `{key} = [...]` before its first table"
            ),
            fix: format!(
                "write `{key} = [...]` in {CONFIG} at the start of a line, before its first table"
            ),
        }),
    }
}

/// `text` without `key`: its lines, and the comment lines just above them
/// that name it. Refused when `key` is not written as a line `<key> = ...`
/// before the first table.
pub(crate) fn without(text: &str, key: &str) -> Result<String, Refusal> {
    let mut lines: Vec<&str> = text.lines().collect();
    let span = key_lines(&lines, key)?;
    let mut start = span.start;
    while start > 0
        && lines[start - 1].trim_start().starts_with('#')
        && lines[start - 1].contains(key)
    {
        start -= 1;
    }
    lines.drain(start..span.end);
    Ok(lines.join("\n") + "\n")
}
