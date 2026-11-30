//! The tool names, in one place (T298). LARIS follows the split of Claude's tool reference: **client tools** are
//! run by the application that holds the files and the machine (the terminal client), **server tools** are run by
//! the LARIS server inside the answer's tool loop, for every client.
//!
//! | Tool | Kind | After Claude's |
//! | --- | --- | --- |
//! | `memory` | client | memory tool (`memory_20250818`) |
//! | `bash` | client | bash tool (`bash_20250124`) |
//! | `str_replace_based_edit_tool` | client | text editor tool (`text_editor_20250728`) |
//! | `browser_*` | client | browser use toolset (`browser_toolset_20260801`), driven through a browser MCP server |
//! | `web_search` | server | web search tool |
//! | `web_fetch` | server | web fetch tool |
//! | `code_execution` | server | code execution tool |
//! | `advisor` | server | advisor tool |
//!
//! The other tools are custom tools of LARIS itself, as an application adds its own beside Claude's: on the client
//! `glob`, `grep`, `now`, `use_skill` and the knowledge tools; on the server `paper_search` and the research-gap
//! analysis.

/// The text editor: `view`, `create`, `str_replace`, `insert`.
pub const TEXT_EDITOR: &str = "str_replace_based_edit_tool";
/// One shell command.
pub const BASH: &str = "bash";
/// The memory folder: `view`, `create`, `str_replace`, `insert`, `delete`, `rename` under `/memories`.
pub const MEMORY: &str = "memory";
/// The prefix of every member of the browser toolset (`browser_navigate`, `browser_read_page`, ...).
pub const BROWSER_PREFIX: &str = "browser_";
/// Files by a glob pattern (custom).
pub const GLOB: &str = "glob";
/// Lines by a regular expression (custom).
pub const GREP: &str = "grep";
/// The date, time and machine (custom).
pub const NOW: &str = "now";
/// A skill's instructions (custom).
pub const USE_SKILL: &str = "use_skill";

/// Pages of the web, through a search API.
pub const WEB_SEARCH: &str = "web_search";
/// The text of one public page or PDF.
pub const WEB_FETCH: &str = "web_fetch";
/// Scholarly works, through a works index (custom).
pub const PAPER_SEARCH: &str = "paper_search";
/// Python or a shell script in the server's sandbox.
pub const CODE_EXECUTION: &str = "code_execution";
/// A plan or a course correction from the model in its reasoning mode, over the whole conversation.
pub const ADVISOR: &str = "advisor";

/// The client tools after Claude's design.
pub const CLIENT_TOOLS: [&str; 3] = [MEMORY, BASH, TEXT_EDITOR];
/// The server tools after Claude's design, then the custom one.
pub const SERVER_TOOLS: [&str; 5] = [WEB_SEARCH, WEB_FETCH, CODE_EXECUTION, ADVISOR, PAPER_SEARCH];

/// Whether `name` is a member of the browser toolset.
pub fn is_browser(name: &str) -> bool {
    name.starts_with(BROWSER_PREFIX)
}
