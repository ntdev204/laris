//! Client tools (T298): the tools the application that holds the files and the machine runs, as Claude's client
//! tools are run by the caller. After Claude's: [`memory`](crate::names::MEMORY), [`bash`](crate::names::BASH),
//! the text editor [`str_replace_based_edit_tool`](crate::names::TEXT_EDITOR) and the browser toolset
//! ([`BrowserTools`], over a browser MCP server). Custom ones beside them: `glob`, `grep`, `now`, `use_skill`, and
//! the knowledge tools of [`crate::knowledge`].

pub(crate) mod bash;
mod browser;
pub(crate) mod edit;
mod memory;
mod now;
mod search;
mod skill;
mod text_editor;

pub use browser::BrowserTools;

use crate::context::Context;
use crate::registry::LocalTool;
use std::sync::Arc;

/// Every built-in client tool over `ctx`: the memory tool only with a memory folder.
pub(crate) fn tools(ctx: &Arc<Context>) -> Vec<LocalTool> {
    let mut all = vec![text_editor::tool(ctx), bash::tool(ctx)];
    if ctx.memory_dir.is_some() {
        all.push(memory::tool(ctx));
    }
    all.extend(search::tools(ctx));
    all.push(skill::tool(ctx));
    all.push(now::tool());
    all
}
