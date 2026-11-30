//! What an approval shows: for a file, a diff of what the call would change.

use laris_tools::Scope;
use serde_json::{Map, Value};

/// Lines of a preview kept.
const MAX_LINES: usize = 80;
/// Most lines compared; a longer file gets a summary instead of a diff.
const MAX_COMPARED: usize = 2_000;

/// The preview of a call that changes a file (T298): the text editor's and the memory tool's `create`,
/// `str_replace` and `insert`; `None` for any other call.
pub fn preview(tool: &str, arguments: &Map<String, Value>, scope: &Scope) -> Option<String> {
    let tool = tool.to_lowercase();
    if tool != laris_tools::names::TEXT_EDITOR && tool != laris_tools::names::MEMORY {
        return None;
    }
    let path = arguments.get("path").and_then(Value::as_str)?;
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    // a memory path (`/memories/...`) is shown as it is; a project path relative to the project
    let located = (tool == laris_tools::names::TEXT_EDITOR)
        .then(|| scope.locate(path))
        .flatten();
    let shown = located
        .as_ref()
        .and_then(|p| scope.relative_to_root(p))
        .unwrap_or_else(|| path.to_owned());
    match text("command")? {
        "create" => {
            let new = text("file_text")?;
            let old = located.and_then(|p| std::fs::read_to_string(p).ok());
            Some(diff(&shown, old.as_deref().unwrap_or(""), new))
        }
        "str_replace" => Some(diff(&shown, text("old_str")?, text("new_str")?)),
        "insert" => Some(diff(&shown, "", text("insert_text")?)),
        _ => None,
    }
}

/// A line diff: `-` removed, `+` added, no context; the common head and tail are left out.
pub fn diff(name: &str, old: &str, new: &str) -> String {
    let before: Vec<&str> = old.lines().collect();
    let after: Vec<&str> = new.lines().collect();
    let head = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let tail = before[head..]
        .iter()
        .rev()
        .zip(after[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = &before[head..before.len() - tail];
    let added = &after[head..after.len() - tail];
    let mut out = vec![format!("--- {name}"), format!("+++ {name}")];
    if removed.len() > MAX_COMPARED || added.len() > MAX_COMPARED {
        out.push(format!(
            "{} lines replaced by {} lines",
            removed.len(),
            added.len()
        ));
    } else {
        out.push(format!("@@ line {} @@", head + 1));
        out.extend(removed.iter().map(|l| format!("-{l}")));
        out.extend(added.iter().map(|l| format!("+{l}")));
    }
    if out.len() > MAX_LINES {
        let more = out.len() - MAX_LINES;
        out.truncate(MAX_LINES);
        out.push(format!("… ({more} more lines)"));
    }
    out.join("\n")
}
