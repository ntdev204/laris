//! What the text editor and the memory tool share: reading and writing a text file, and the commands `view`,
//! `create`, `str_replace` and `insert` on a path already resolved and judged by the tool.

use crate::args::{opt_u64, string};
use crate::context::Context;
use crate::error::ToolError;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

type Args = Map<String, Value>;

/// Folders a listing does not enter.
pub(crate) const SKIPPED_DIRS: [&str; 6] = [
    ".git",
    "node_modules",
    "__pycache__",
    ".venv",
    ".mypy_cache",
    ".ruff_cache",
];
/// Entries of a folder listing given back.
const MAX_ENTRIES: usize = 500;

/// Reads a text file as UTF-8 (invalid bytes replaced); refuses files over `limit` bytes and binary files.
pub(crate) fn read_text(path: &Path, limit: u64) -> Result<String, ToolError> {
    let size = std::fs::metadata(path)
        .map_err(|e| ToolError::io("unreadable", "cannot read the file", &e))?
        .len();
    if size > limit {
        return Err(ToolError::new(
            "too_large",
            format!("the file is larger than {limit} bytes"),
        ));
    }
    let data =
        std::fs::read(path).map_err(|e| ToolError::io("unreadable", "cannot read the file", &e))?;
    if data.iter().take(8192).any(|b| *b == 0) {
        return Err(ToolError::new("binary", "this looks like a binary file"));
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

/// Replaces `path` with `text` in one step (a temporary file, then a rename), keeping its permissions.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), ToolError> {
    let io = |e: std::io::Error| ToolError::io("write_failed", "cannot write the file", &e);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".laris-tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text).map_err(io)?;
    if let Ok(meta) = std::fs::metadata(path) {
        std::fs::set_permissions(&temp, meta.permissions()).ok();
    }
    std::fs::rename(&temp, path).map_err(|e| {
        std::fs::remove_file(&temp).ok();
        io(e)
    })
}

/// The text with `old` replaced by `new`, which needs exactly one match.
pub(crate) fn replace_once(text: &str, old: &str, new: &str) -> Result<String, ToolError> {
    if old.is_empty() {
        return Err(ToolError::new(
            "invalid_arguments",
            "old_str must not be empty",
        ));
    }
    if old == new {
        return Err(ToolError::new(
            "no_change",
            "old_str and new_str are the same",
        ));
    }
    let count = text.matches(old).count();
    if count == 0 {
        return Err(ToolError::new(
            "not_found",
            "old_str was not found in the file; it must match exactly, whitespace included",
        ));
    }
    if count > 1 {
        return Err(ToolError::new(
            "not_unique",
            format!("old_str appears {count} times; add surrounding lines to make it unique"),
        )
        .with("matches", count));
    }
    Ok(text.replacen(old, new, 1))
}

/// `text` with `insert` placed after line `after` (0 puts it first). The inserted text ends its own line.
pub(crate) fn insert_after(text: &str, after: usize, insert: &str) -> Result<String, ToolError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    if after > lines.len() {
        return Err(ToolError::new(
            "invalid_arguments",
            format!(
                "insert_line {after} is past the end of the file ({} lines)",
                lines.len()
            ),
        ));
    }
    let mut out = String::with_capacity(text.len() + insert.len() + 2);
    for line in &lines[..after] {
        out.push_str(line);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(insert);
    if !insert.ends_with('\n') {
        out.push('\n');
    }
    for line in &lines[after..] {
        out.push_str(line);
    }
    Ok(out)
}

/// How one tool shows and saves its files.
pub(crate) struct Place<'a> {
    pub ctx: &'a Context,
    /// The name a checkpoint records.
    pub tool: &'a str,
    /// The path as the model wrote it back.
    pub shown: String,
}

impl Place<'_> {
    /// Writes `text` to `path`, its old content checkpointed first.
    pub(crate) fn save(&self, path: &Path, text: &str) -> Result<(), ToolError> {
        if text.len() as u64 > self.ctx.limits.edit_max_bytes {
            return Err(ToolError::new("too_large", "the file would be too large"));
        }
        let saved = self
            .ctx
            .checkpoints
            .as_ref()
            .map(|c| c.record(path, self.tool))
            .transpose()?;
        if let Err(error) = write_atomic(path, text) {
            if let (Some(c), Some(seq)) = (&self.ctx.checkpoints, saved) {
                c.discard(seq);
            }
            return Err(error);
        }
        Ok(())
    }

    /// `view` of a file: numbered lines, within `view_range` (`[start, end]`, 1-based, `end` -1 for the last line)
    /// and `max_characters`.
    pub(crate) fn view_file(&self, path: &Path, args: &Args) -> Result<Value, ToolError> {
        let text = read_text(path, self.ctx.limits.edit_max_bytes)?;
        let lines: Vec<&str> = text.lines().collect();
        let max = usize::try_from(self.ctx.limits.read_max_lines).unwrap_or(usize::MAX);
        let (start, end) = match args.get("view_range") {
            None | Some(Value::Null) => (1, lines.len().min(max)),
            Some(Value::Array(range)) if range.len() == 2 => {
                let start = range[0].as_u64().unwrap_or(0) as usize;
                let (end, to_end) = match range[1].as_i64() {
                    Some(-1) => (lines.len(), true),
                    Some(n) if n >= 1 => (n as usize, false),
                    _ => (0, false),
                };
                if start < 1 || (!to_end && end < start) {
                    return Err(ToolError::new(
                        "invalid_arguments",
                        "view_range is [first, last] with 1 <= first <= last, or last -1 for the end",
                    ));
                }
                (start, end.min(lines.len()).min(start - 1 + max))
            }
            Some(_) => {
                return Err(ToolError::new(
                    "invalid_arguments",
                    "view_range is two integers [first, last]",
                ));
            }
        };
        let from = (start - 1).min(lines.len());
        let to = end.max(from).min(lines.len());
        let limit = opt_u64(args, "max_characters").map_or(usize::MAX, |n| n.max(1) as usize);
        let mut numbered = String::new();
        let mut shown_to = from;
        for (i, line) in lines[from..to].iter().enumerate() {
            let row = format!("{:>6}\t{line}\n", from + i + 1);
            if numbered.chars().count() + row.chars().count() > limit {
                break;
            }
            numbered.push_str(&row);
            shown_to = from + i + 1;
        }
        Ok(json!({
            "path": self.shown,
            "total_lines": lines.len(),
            "start": start,
            "end": shown_to,
            "text": numbered.trim_end_matches('\n'),
            "truncated": shown_to < lines.len() && (shown_to < end || end < lines.len()),
        }))
    }

    /// `view` of a folder: what it holds, two levels deep, hidden entries and build folders left out.
    pub(crate) fn view_dir(
        &self,
        path: &Path,
        hide: impl Fn(&Path) -> bool,
        display: impl Fn(&Path) -> String,
    ) -> Value {
        let mut entries = Vec::new();
        let mut stack = vec![(path.to_path_buf(), 1)];
        let mut truncated = false;
        while let Some((folder, depth)) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut found: Vec<_> = read.filter_map(Result::ok).collect();
            found.sort_by_key(std::fs::DirEntry::file_name);
            let mut below = Vec::new();
            for entry in found {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let child = entry.path();
                if name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref()) || hide(&child) {
                    continue;
                }
                if entries.len() >= MAX_ENTRIES {
                    truncated = true;
                    break;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    entries.push(
                        json!({"path": format!("{}/", display(&child)), "kind": "directory"}),
                    );
                    if depth < 2 {
                        below.push((child, depth + 1));
                    }
                } else {
                    let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    entries.push(json!({"path": display(&child), "kind": "file", "bytes": bytes}));
                }
            }
            stack.extend(below.into_iter().rev());
        }
        json!({"path": self.shown, "kind": "directory", "entries": entries, "truncated": truncated})
    }

    /// `create`: the whole file.
    pub(crate) fn create(&self, path: &Path, args: &Args) -> Result<Value, ToolError> {
        if path.is_dir() {
            return Err(ToolError::new("is_directory", "the path is a folder"));
        }
        let text = (self.ctx.redact)(string(args, "file_text")?); // never persist a credential
        let created = !path.exists();
        self.save(path, &text)?;
        Ok(json!({"path": self.shown, "bytes": text.len(), "created": created}))
    }

    /// `str_replace`: one exact piece of text.
    pub(crate) fn str_replace(&self, path: &Path, args: &Args) -> Result<Value, ToolError> {
        if !path.is_file() {
            return Err(ToolError::new("not_found", "no such file"));
        }
        let old = string(args, "old_str")?;
        let new = (self.ctx.redact)(string(args, "new_str")?);
        let before = read_text(path, self.ctx.limits.edit_max_bytes)?;
        let after = replace_once(&before, old, &new)?;
        self.save(path, &after)?;
        Ok(json!({"path": self.shown, "replacements": 1}))
    }

    /// `insert`: text after a line.
    pub(crate) fn insert(&self, path: &Path, args: &Args) -> Result<Value, ToolError> {
        if !path.is_file() {
            return Err(ToolError::new("not_found", "no such file"));
        }
        let line = opt_u64(args, "insert_line")
            .ok_or_else(|| ToolError::new("invalid_arguments", "missing argument `insert_line`"))?
            as usize;
        let text = (self.ctx.redact)(string(args, "insert_text")?);
        let before = read_text(path, self.ctx.limits.edit_max_bytes)?;
        let after = insert_after(&before, line, &text)?;
        self.save(path, &after)?;
        Ok(json!({"path": self.shown, "inserted_after": line}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_keeps_the_lines() {
        assert_eq!(insert_after("a\nb\n", 0, "x").unwrap(), "x\na\nb\n");
        assert_eq!(insert_after("a\nb\n", 1, "x\n").unwrap(), "a\nx\nb\n");
        assert_eq!(insert_after("a\nb", 2, "x").unwrap(), "a\nb\nx\n");
        assert!(insert_after("a\n", 2, "x").is_err());
    }

    #[test]
    fn replace_needs_one_match() {
        assert_eq!(replace_once("a b a", "b", "c").unwrap(), "a c a");
        assert_eq!(
            replace_once("a b a", "a", "c").unwrap_err().code,
            "not_unique"
        );
        assert_eq!(replace_once("a", "z", "c").unwrap_err().code, "not_found");
    }
}
