//! `memory`, after Claude's memory tool (`memory_20250818`): a folder of notes the model keeps across sessions,
//! seen as `/memories`. Commands: `view`, `create`, `str_replace`, `insert`, `delete` and `rename`. The client keeps
//! the files (the project's memory folder); nothing leaves the machine. Every path must lie under `/memories`: a
//! `..`, another root or a link out of the folder is refused. `view` reads; the other commands are asked about and
//! checkpointed, so `/rewind` undoes them.

use super::edit::Place;
use crate::args::{object_schema, string};
use crate::context::Context;
use crate::error::ToolError;
use crate::names::MEMORY;
use crate::registry::LocalTool;
use serde_json::{Map, Value, json};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

type Args = Map<String, Value>;

/// The root the model sees.
pub(crate) const ROOT: &str = "/memories";
/// The commands that only read.
pub(crate) const READ_COMMANDS: [&str; 1] = ["view"];

pub(crate) fn tool(ctx: &Arc<Context>) -> LocalTool {
    let ctx = Arc::clone(ctx);
    LocalTool::new(
        MEMORY,
        "Your memory folder `/memories`, kept across sessions: check it before a task and record there what you \
         learn that a later session needs (facts about the user and the project, decisions, progress). Commands: \
         `view` (path: a folder lists its files, a file shows numbered lines, view_range [first, last]), `create` \
         (path, file_text: a new file), `str_replace` (path, old_str, new_str), `insert` (path, insert_line, \
         insert_text), `delete` (path) and `rename` (old_path, new_path). Every path starts with /memories. \
         Changes need approval.",
        object_schema(
            json!({
                "command": {"type": "string",
                            "enum": ["view", "create", "str_replace", "insert", "delete", "rename"]},
                "path": {"type": "string", "description": "A path under /memories"},
                "view_range": {"type": "array", "items": {"type": "integer"}},
                "file_text": {"type": "string"},
                "old_str": {"type": "string"},
                "new_str": {"type": "string"},
                "insert_line": {"type": "integer", "minimum": 0},
                "insert_text": {"type": "string"},
                "old_path": {"type": "string"},
                "new_path": {"type": "string"},
            }),
            &["command"],
        ),
        true,
        false,
        move |args: &Args| run(&ctx, args),
    )
    .read_only_commands(&READ_COMMANDS)
}

/// `/memories/a/b.md` as a path inside `folder`; anything outside is refused.
pub(crate) fn locate(folder: &Path, raw: &str) -> Result<PathBuf, ToolError> {
    let refuse = || {
        ToolError::new(
            "outside_memory",
            format!("`{raw}` is not under {ROOT}: every memory path starts with {ROOT}"),
        )
    };
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix(ROOT)
        .filter(|r| r.is_empty() || r.starts_with('/'))
        .ok_or_else(refuse)?;
    let mut path = folder.to_path_buf();
    for part in Path::new(rest.trim_start_matches('/')).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            _ => return Err(refuse()),
        }
    }
    // a link inside the folder must not lead out of it
    let mut probe = path.as_path();
    while !probe.exists() {
        match probe.parent() {
            Some(parent) => probe = parent,
            None => break,
        }
    }
    if let (Ok(real), Ok(base)) = (probe.canonicalize(), folder.canonicalize())
        && probe.starts_with(folder)
        && !real.starts_with(&base)
    {
        return Err(refuse());
    }
    Ok(path)
}

fn shown(folder: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(folder).unwrap_or(path);
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        ROOT.to_owned()
    } else {
        format!("{ROOT}/{}", parts.join("/"))
    }
}

fn run(ctx: &Context, args: &Args) -> Result<Value, ToolError> {
    let Some(folder) = &ctx.memory_dir else {
        return Err(ToolError::new(
            "no_memory",
            "there is no memory folder for this project",
        ));
    };
    let command = string(args, "command")?;
    if command == "rename" {
        return rename(ctx, folder, args);
    }
    let path = locate(folder, string(args, "path")?)?;
    let place = Place {
        ctx,
        tool: MEMORY,
        shown: shown(folder, &path),
    };
    match command {
        "view" if path == *folder && !path.exists() => {
            Ok(json!({"path": ROOT, "kind": "directory", "entries": [], "truncated": false}))
        }
        "view" if path.is_dir() => Ok(place.view_dir(&path, |_| false, |p| shown(folder, p))),
        "view" if path.is_file() => place.view_file(&path, args),
        "view" => Err(ToolError::new(
            "not_found",
            format!("{} does not exist", place.shown),
        )),
        "create" => {
            if path == *folder {
                return Err(ToolError::new(
                    "is_directory",
                    "the path is the memory folder",
                ));
            }
            if path.exists() {
                return Err(ToolError::new(
                    "already_exists",
                    format!(
                        "{} already exists: change it with str_replace or insert",
                        place.shown
                    ),
                ));
            }
            place.create(&path, args)
        }
        "str_replace" => place.str_replace(&path, args),
        "insert" => place.insert(&path, args),
        "delete" => delete(ctx, folder, &path, &place.shown),
        other => Err(ToolError::new(
            "invalid_arguments",
            format!(
                "unknown command `{other}`: view, create, str_replace, insert, delete or rename"
            ),
        )),
    }
}

fn delete(ctx: &Context, folder: &Path, path: &Path, shown: &str) -> Result<Value, ToolError> {
    if path == folder {
        return Err(ToolError::new(
            "invalid_arguments",
            "the memory folder itself cannot be deleted",
        ));
    }
    if path.is_dir() {
        let empty = std::fs::read_dir(path).is_ok_and(|mut r| r.next().is_none());
        if !empty {
            return Err(ToolError::new(
                "not_empty",
                format!("{shown} is a folder with files: delete them first"),
            ));
        }
        std::fs::remove_dir(path)
            .map_err(|e| ToolError::io("delete_failed", "cannot delete the folder", &e))?;
        return Ok(json!({"path": shown, "deleted": true}));
    }
    if !path.is_file() {
        return Err(ToolError::new(
            "not_found",
            format!("{shown} does not exist"),
        ));
    }
    let saved = ctx
        .checkpoints
        .as_ref()
        .map(|c| c.record(path, MEMORY))
        .transpose()?;
    if let Err(e) = std::fs::remove_file(path) {
        if let (Some(c), Some(seq)) = (&ctx.checkpoints, saved) {
            c.discard(seq);
        }
        return Err(ToolError::io("delete_failed", "cannot delete the file", &e));
    }
    Ok(json!({"path": shown, "deleted": true}))
}

fn rename(ctx: &Context, folder: &Path, args: &Args) -> Result<Value, ToolError> {
    let from = locate(folder, string(args, "old_path")?)?;
    let to = locate(folder, string(args, "new_path")?)?;
    if !from.is_file() {
        return Err(ToolError::new(
            "not_found",
            format!("{} does not exist", shown(folder, &from)),
        ));
    }
    if to.exists() {
        return Err(ToolError::new(
            "already_exists",
            format!("{} already exists", shown(folder, &to)),
        ));
    }
    let text = super::edit::read_text(&from, ctx.limits.edit_max_bytes)?;
    let place = Place {
        ctx,
        tool: MEMORY,
        shown: shown(folder, &to),
    };
    // the new file is written (and checkpointed as new), then the old one is deleted (and checkpointed): `/rewind`
    // of both brings the old name back
    place.save(&to, &text)?;
    delete(ctx, folder, &from, &shown(folder, &from))?;
    Ok(json!({"old_path": shown(folder, &from), "new_path": place.shown}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_under_the_root_are_taken() {
        let folder = Path::new("/x/memory");
        assert_eq!(locate(folder, "/memories").unwrap(), folder);
        assert_eq!(
            locate(folder, "/memories/a/b.md").unwrap(),
            folder.join("a/b.md")
        );
        for bad in [
            "/memoriesx/a",
            "memories/a",
            "/etc/passwd",
            "/memories/../x",
            "/memories/a/../../b",
        ] {
            assert_eq!(
                locate(folder, bad).unwrap_err().code,
                "outside_memory",
                "{bad}"
            );
        }
    }
}
