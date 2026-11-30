//! `str_replace_based_edit_tool`, the text editor after Claude's `text_editor_20250728`: `view` (a file with line
//! numbers, or a folder two levels deep), `create`, `str_replace` and `insert`, on the project folder and the extra
//! folders only. `view` reads; every other command changes a file, is asked about, and is checkpointed first.

use super::edit::Place;
use crate::args::{object_schema, string};
use crate::context::Context;
use crate::error::ToolError;
use crate::names::TEXT_EDITOR;
use crate::registry::LocalTool;
use serde_json::{Map, Value, json};
use std::sync::Arc;

type Args = Map<String, Value>;

/// The commands that only read.
pub(crate) const READ_COMMANDS: [&str; 1] = ["view"];

pub(crate) fn tool(ctx: &Arc<Context>) -> LocalTool {
    let ctx = Arc::clone(ctx);
    LocalTool::new(
        TEXT_EDITOR,
        "View, create and edit text files of the project. Commands: `view` (path; a file is shown with line numbers, \
         view_range [first, last] with last -1 for the end; a folder is listed two levels deep), `create` (path, \
         file_text: the whole file), `str_replace` (path, old_str, new_str: old_str must match exactly once, \
         whitespace included) and `insert` (path, insert_line, insert_text: after that line, 0 for the start). \
         Paths are relative to the project folder. Every change needs approval and is checkpointed.",
        object_schema(
            json!({
                "command": {"type": "string", "enum": ["view", "create", "str_replace", "insert"]},
                "path": {"type": "string", "description": "Path relative to the project folder"},
                "view_range": {"type": "array", "items": {"type": "integer"}},
                "max_characters": {"type": "integer", "minimum": 1},
                "file_text": {"type": "string"},
                "old_str": {"type": "string"},
                "new_str": {"type": "string"},
                "insert_line": {"type": "integer", "minimum": 0},
                "insert_text": {"type": "string"},
            }),
            &["command", "path"],
        ),
        true,
        true,
        move |args: &Args| run(&ctx, args),
    )
    .read_only_commands(&READ_COMMANDS)
}

fn run(ctx: &Context, args: &Args) -> Result<Value, ToolError> {
    let command = string(args, "command")?;
    let raw = string(args, "path")?;
    let write = command != "view";
    let path = ctx.scope.resolve(raw, write)?;
    let place = Place {
        ctx,
        tool: TEXT_EDITOR,
        shown: ctx.scope.display(&path),
    };
    match command {
        "view" if path.is_dir() => {
            Ok(place.view_dir(&path, |p| ctx.scope.is_secret(p), |p| ctx.scope.display(p)))
        }
        "view" if path.is_file() => place.view_file(&path, args),
        "view" => Err(ToolError::new("not_found", "no such file or folder")),
        "create" => place.create(&path, args),
        "str_replace" => place.str_replace(&path, args),
        "insert" => place.insert(&path, args),
        other => Err(ToolError::new(
            "invalid_arguments",
            format!("unknown command `{other}`: view, create, str_replace or insert"),
        )),
    }
}
