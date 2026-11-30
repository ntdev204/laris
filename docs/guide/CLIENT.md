---
document_id: "DOC-GUIDE-CLIENT-001"
title: "Using the laris terminal interface"
document_type: "architecture"
status: "DRAFT"
version: "0.1.0"
created_at: "2026-11-19"
updated_at: "2026-11-19"
owner: "LARIS Architecture Team"
reviewers: []
source_of_truth: true
related_documents:
  - "docs/development/DOCUMENTATION.md"
decision_references:
  - "ADR-021"
change_summary: "Guide entries for the commands, input forms, approvals and login of the interface (T158)."
---

# The `laris` terminal interface

Installing `laris` (one command per platform) and making a release are described in `DISTRIBUTION.md`.

Run `laris` with no arguments in a terminal. For scripts and pipes use `laris -p` (see `laris -p --help` through the
usage text of the binary). The model behind the system is qualified (approved 2026-11-30); answers cite their sources.

## Signing in

On the first start the interface asks for your API key inside a masked form: nothing you type is shown, logged or kept
after it is sent. The key is saved (file mode 0600) only after the server accepts it. A refused key opens the form again
with the reason. `LARIS_API_KEY` in the environment wins over the saved key.

## Keys

| Key | What it does |
| :--- | :--- |
| Enter | Send the message. |
| Shift+Enter, Alt+Enter, Ctrl+J, or `\` then Enter | New line in the input box. |
| Esc | Interrupt the running turn (the turn ends before its next step). |
| Ctrl+C | Clear the box; on an empty box press it twice to leave. |
| Ctrl+D | Leave, when the box is empty. |
| Ctrl+R | Search the history; Ctrl+R again for an older match; Enter uses it; Esc cancels. |
| Tab | Complete `/command` (first word) or `@path`. Suggestions also appear as you type: `/` opens the list of commands and each character narrows it (names that start with the text first, then names that contain it); Tab or the arrows move in the menu, Enter chooses, Esc closes. |
| Shift+Tab | Next permission mode. |
| Ctrl+U, Ctrl+K, Ctrl+W | Delete to the start of the line, to its end, the word before the cursor. |

Typing while the agent works is allowed: the message waits below the conversation, marked `(queued)`, and starts when
the turn before it ends.

## Approvals

A call that changes a file or runs a command asks first. The request shows the tool, its arguments, the reason, the
rule an "always" answer would save and, for a file change, the diff. Choose with the arrows and Enter, or press `y`
(once), `n` or Esc (no), or a number: this once, this session, this project, everywhere. A refusal is final for that
call and the model is told.

## Commands

Type `/` to list them; each character narrows the list. These are built in:

| Command | What it does |
| :--- | :--- |
| `/help` | Show the commands. |
| `/clear` | Clear the screen (the session goes on). |
| `/exit` | Leave. |
| `/restart` | Leave and start Laris again, going on with this session. Use it when the notice above the input box says an update is installed. |
| `/mode [auto\|default\|acceptEdits\|plan\|bypass]` | Show or change the permission mode. `auto` (the default) runs changes and commands without asking, except those that fit `permissions.autoAsk` (by default: `sudo`, recursive deletion of `/`, `~` or a parent, `git push`, `git reset --hard`, `git clean`, disk and power commands). `bypass` is refused unless the installation's policy allows it. |
| `/status` | Show the session, server and project. |
| `/usage` | Tokens this session used (prompt, answer, requests), and the key's used, limit and left from the server. |
| `/context` | How full the context window is, with the point where compaction starts. Empty until the first answer. |
| `/model` | The models the server offers. |
| `/mcp` | The MCP servers the user configured, whether each runs, and how many tools it gave. |
| `/config` | The session's server, project, mode, sandbox, context window and session id. |
| `/export [file]` | Save the conversation as Markdown, by default to `.laris/exports/<session>.md` in the project. |
| `/rewind [steps]` | Undo the last file changes the session made (one step by default). |
| `/login` | Enter an API key. |
| `/logout` | Remove the saved API key and sign in again. |

### Custom commands

A Markdown file `commands/<name>.md` in `~/.laris/` or in the project's `.laris/` is the command `/<name>`; a folder
makes a prefix (`review/pr.md` is `/review:pr`). The project's file wins over the home's, and a custom command never
replaces a built-in one. An optional header says `description:`. The body is sent as your message with `$ARGUMENTS`
replaced by everything typed after the name and `$1` to `$9` by its words; a body without a placeholder gets the
arguments added at the end. Files larger than 64 KiB and links are ignored.

## Client tools and server tools

The tools follow Claude's split (ADR-027). **Client tools** run on your machine, inside the project and the OS
sandbox; **server tools** run on the LARIS server, which offers them to every client and returns only their results.

| Side | Tool | What it does |
| :--- | :--- | :--- |
| client | `str_replace_based_edit_tool` | `view` a file (with `view_range`) or a folder; `create`, `str_replace` (one exact match), `insert` after a line. Only `view` runs without asking. |
| client | `bash` | Runs one command in the project folder, in the sandbox when the machine has one; `restart` starts a fresh shell. |
| client | `memory` | Notes kept across sessions under `/memories` (the project's memory folder): `view`, `create`, `str_replace`, `insert`, `delete`, `rename`. |
| client | `glob`, `grep`, `now`, `use_skill` | Find files and lines, the date and time, load a skill. |
| server | `web_search` | Searches through the deployment's own search API (SearXNG, JSON). |
| server | `web_fetch` | Reads one public page and returns its text (section below). |
| server | `paper_search` | Searches scholarly papers through Semantic Scholar when the server has its API key, otherwise (or when Semantic Scholar fails) through OpenAlex, and returns title, year, authors, DOI, abstract and a free full text address (arXiv first). `source` says which index answered. |
| server | `code_execution` | Runs Python or a shell in a sandbox with no network, in a folder kept for the answer. Offered only when the server turns it on and its sandbox works. |
| server | `browser_*` | A real browser on the server (Playwright): navigate, read the page, click, type, keys, tabs. Nothing to install: every client gets it, and the page stays open while the answer runs. Addresses on a private network, blocked domains and pages a site's robots.txt keeps from programs are refused. A terminal that configures its own browser (below) uses that one instead. |
| server | `advisor` | The served model reads the whole conversation, reasoning, and gives the assistant a plan or a correction. Offered only when the server turns it on; a few calls per answer. |

`web_fetch` reads a page built by scripts (whose HTML holds almost no text) through a Playwright browser on the server;
a page that refused is never sent to the browser. `web_fetch` behaves as a well-mannered program: it sends `laris/<version> (+contact)` as its `User-Agent`, follows
the site's `robots.txt`, waits between requests to the same site, caches what it read for a while, and refuses
addresses on a private network and the server's blocked domains. A page a site refuses to programs stays unread; the
tool never pretends to be a person or works around a check. Pages and results are third-party data and are marked
untrusted. Server settings: `LARIS_SERVER__WEB_SEARCH_URL`, `LARIS_SERVER__WEB_CONTACT`,
`LARIS_SERVER__WEB_HOST_INTERVAL_MS`, `LARIS_SERVER__WEB_BLOCKED_DOMAINS`, `LARIS_SERVER__CODE_EXECUTION`,
`LARIS_SERVER__ADVISOR`, `LARIS_SERVER__WEB_PAPER_SOURCE`, `LARIS_SERVER__SEMANTIC_SCHOLAR_KEY_FILE` (a Docker secret,
`docker/secrets/semantic_scholar_key`), `LARIS_SERVER__WEB_RENDER_URL` and their siblings (`docker/laris.env.example`).

The server's browser needs nothing on your machine. To use a browser of your own instead (it can open pages on your
own machine or network, which the server's cannot), install Playwright's Chromium once (Node.js is needed):

```sh
npx -y -p @playwright/mcp@0.0.85 playwright install chromium
export PLAYWRIGHT_BROWSERS_PATH="$HOME/.cache/ms-playwright"   # e.g. in ~/.bashrc
```

and add Playwright MCP to `~/.laris/settings.json`:

```json
{
  "mcp": {
    "browser": "playwright",
    "servers": {
      "playwright": {
        "command": "npx",
        "args": ["-y", "@playwright/mcp@0.0.85", "--headless", "--browser=chromium", "--isolated",
                 "--timeout-action=15000"],
        "env": ["PLAYWRIGHT_BROWSERS_PATH"]
      }
    }
  }
}
```

The server runs in the sandbox with `~/.laris/mcp` as its home, so it finds the browser through
`PLAYWRIGHT_BROWSERS_PATH`; `--browser=chromium` uses Playwright's Chromium rather than an installed Google Chrome,
which does not start in the sandbox.

The interface does not draw tool calls or their results, failed ones included: they are the model's working steps. A change a tool made to a file is still shown as a diff, and an approval is still asked. `laris -p --output-format stream-json` keeps every `tool_call` and `tool_result` event for programs. A call repeated in one turn is not run again: it gets its earlier result.

## MCP servers

The client can start other tools as MCP servers (the Model Context Protocol) and offer their tools to the model as `mcp__<server>__<tool>`. None is configured by default. To add one, put an entry in `mcp.servers` in `~/.laris/settings.json` (`command`, `args`, `env` as variable names whose values are read from the environment, `startTimeoutSeconds`, `callTimeoutSeconds`); `mcp.enabled` turns the mechanism off. Each server runs inside the OS sandbox with a network, and may write only to `~/.laris/mcp/`; without a sandbox none is started. Their results are untrusted data, and their tools ask first unless a rule such as `mcp__myserver__*` allows them. Only the user's own settings are read: a project cannot add a server. `/mcp` shows what is running.

## Input forms

| Form | What it does |
| :--- | :--- |
| `@path` | Adds the file (up to 64 KiB, at most 8 per message) or the folder listing to the message. Only what the tools may read: a path outside the project folders and files that hold secrets (`.env` and the like) are left as written. |
| `!command` | Runs the shell command now, shows it as a tool block, and tells the model about it with your next message. It runs the way the `bash` tool does, in the sandbox when the machine has one. |
| `# note` | Adds `- note` to the project's `.laris/LARIS.md`. |

## Review by the owner

`laris replay FILE` shows a recorded scenario through the interface without a server or a key. The snapshots reviewed
at 60 and 100 columns are under `crates/laris-tui/tests/snapshots/`. The screenshot review on Linux and on Windows is
done by the owner in a real terminal.
