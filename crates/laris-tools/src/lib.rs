//! Client tools, server tools and the remote tool bridge (SR-H4, T298).
//!
//! The tools follow the split of Claude's tool reference ([`names`]): the [`client`] tools run where the files and
//! the machine are (`memory`, `bash`, the text editor `str_replace_based_edit_tool`, the browser toolset, and the
//! custom `glob`, `grep`, `now`, `use_skill` and knowledge tools), the [`server`] tools run on the LARIS server for
//! every client (`web_search`, `web_fetch`, the custom `paper_search`; the server adds `code_execution` and
//! `advisor`). One [`Registry`] holds the tools of one side and any [`RemoteTools`] source, and is the
//! [`laris_core::ToolRunner`] the loop drives. Every call is
//! checked against the tool's schema; every result, local or remote, is finished in one place: a failure becomes the
//! typed error `{"error": {"code", "message"}}`, a result over `tools.resultMaxChars` is cut, and a tool whose
//! output carries third-party content marks it `"untrusted": true`.
//!
//! Tools work on the project folder and `permissions.additionalDirectories` only ([`Scope`]): a path is resolved
//! before it is judged, secrets are refused, and `.git` and `.laris` are never written. Every change saves the old
//! content to a checkpoint first ([`Checkpoints`]) and [`Registry::rewind`] restores it. Permissions and hooks are
//! T133, the OS sandbox T135, redaction T136; this crate takes a [`Redactor`] and leaves those to them.

mod args;
mod checkpoints;
pub mod client;
mod context;
mod error;
mod glob;
pub mod ingest;
pub mod knowledge;
pub mod mcp;
pub mod names;
pub mod project_vault;
mod registry;
mod scope;
pub mod server;

pub use args::{object_schema, validate};
pub use checkpoints::{Checkpoints, Rewound};
pub use client::BrowserTools;
pub use client::bash::{kill_tree, shell};
pub use context::{Context, Redactor};
pub use error::ToolError;
pub use glob::glob_to_regex;
pub use mcp::{McpLaunch, McpRemote, McpSpec, McpState, McpStatus};
pub use registry::{LocalTool, Registry, RemoteTools, ToolInfo, function_schema};
pub use scope::Scope;
pub use server::{
    Page, PageRenderer, Polite, PoliteSettings, Rendered, WebTransport, blocked as server_blocked,
};
