---
document_id: "DOC-ADR-027"
title: "ADR-027: Client tools and server tools"
document_type: "adr"
status: "ACCEPTED"
version: "0.3.0"
created_at: "2026-11-30"
updated_at: "2026-11-30"
owner: "LARIS Architecture Team"
reviewers: []
source_of_truth: true
related_documents:
  - ".claude/spec/spec.md"
  - ".claude/spec/plan/2-system.md"
  - ".claude/spec/task/2-system.md"
decision_references:
  - "ADR-021"
  - "ADR-025"
change_summary: "Accepted by the owner 2026-11-30 (task T298): tools split into client tools and server tools after Claude's tool reference; names, browser, search, polite fetch, code execution and advisor. A1 (T299): Semantic Scholar for paper_search, Playwright for pages built by scripts. A2 (T301): the browser is a server tool by default."
---

# ADR-027: Client tools and server tools

## Metadata
- **Status:** ACCEPTED on 2026-11-30 by the owner, who set the split and chose among the options in section 4.
- **Task:** T298 · **Decision:** D77 · **Builds on:** ADR-021 (tools, sandbox, permissions), ADR-025 (the loop in the server)
- **Purpose:** a study of system design. The split, the names and the shape of each tool follow Anthropic's public
  tool reference for Claude; Claude (Anthropic) is credited as co-author of the change.

## 1. Context
Tools grew one by one (`Read`, `Write`, `Edit`, `Bash`, `save_memory`, `WebSearch`, `WebFetch`, `PaperSearch`). Where
each ran was decided case by case: the terminal ran the web tools itself, the web client got them from the server.
Claude's platform draws one line: **client tools** run in the caller's application on the user's machine, **server
tools** run on the platform and the caller only sees their results.

## 2. Decision
| Side | Tool | What it does |
|---|---|---|
| client | `str_replace_based_edit_tool` | `view` (file or folder), `create`, `str_replace` (one exact match), `insert` |
| client | `bash` | one command in the project, in the OS sandbox; `restart` |
| client | `memory` | `view`, `create`, `str_replace`, `insert`, `delete`, `rename` under `/memories` |
| client | `browser_*` | a browser driven through an MCP server (`mcp.browser` names it) |
| server | `web_search` | the deployment's search API (SearXNG JSON) |
| server | `web_fetch` | one public page, politely (section 3) |
| server | `paper_search` | OpenAlex works (LARIS-specific) |
| server | `code_execution` | Python or a shell in the sandbox, no network, a folder per answer |
| server | `advisor` | the served model reads the whole conversation, reasoning, and advises |

`glob`, `grep`, `now` and `use_skill` stay client helpers. The server offers its tools to every client; a client tool
named like a server tool is dropped. The old names are gone (generation 2 keeps no compatibility, ADR-021 addendum).

## 3. Search and fetch
- Search only through an API (SearXNG run by the deployment, OpenAlex); never parse a search engine's result pages.
- `web_fetch` sends an honest `User-Agent` (`laris/<version> (+contact)`), follows robots.txt (RFC 9309: the agent's
  own group, longest match, `Allow` on a tie; 4xx allows, 5xx or no answer disallows), waits between requests to one
  host, caches answers, and refuses private addresses and `blocked_domains`.
- A page a site refuses stays unread; the tool never tries to look like a person or to evade an anti-bot check.

## 4. Options chosen by the owner
- Names: Claude's, the old ones dropped (policy 2.4.0 renames every workflow's `allowed_tools`).
- Browser: an MCP server (for example Playwright MCP) mapped onto `browser_*`, no new crate.
- Search: SearXNG run by the deployment, plus OpenAlex.
- Advisor: the served ResearchLLM in reasoning mode, not a second model.

## 4a. Amendment A1 (T299, 2026-11-30, owner: "dùng thêm playwright, tìm báo có thể dùng semantic scholar api")
- `paper_search` asks Semantic Scholar first when the server holds its API key (a Docker secret, sent only to that
  host as `x-api-key`, never to the model), waits out a busy answer, and falls back to OpenAlex, saying so.
- `web_fetch` sends a page whose HTML holds almost no text to a Playwright browser (Playwright MCP 0.0.85 over HTTP,
  its own container, honest `User-Agent`, isolated profile, no capabilities). Only a page that answered is rendered;
  the server checks the address before and after. The terminal's `browser_*` tools use the same Playwright MCP.

## 4b. Amendment A2 (T301, 2026-11-30, owner: "tôi muốn đó là mặc định của server (user không cần phải cài mà vẫn dùng được)")
- `browser_*` move to the server by default: the server offers them to every client and drives the Playwright
  container of A1, one session per answer (closed with the answer, at most `LARIS_SERVER__BROWSER_SESSIONS` at
  once). Every address the browser is sent to, and every page it lands on, must be public, outside the blocked
  domains and allowed by the site's robots.txt; otherwise the browser is sent to a blank page.
- A client that brings its own `browser_*` keeps them (it can reach the user's own machine); the server's are then
  not offered. Browser calls are never answered from the answer's cache.
- This departs from Claude, whose browser is a client tool: the owner chose a browser that needs no install.

## 5. Consequences
- The terminal no longer fetches pages itself; it uses the server's tools.
- `code_execution` is offered only where the sandbox works; otherwise the server says so and leaves it out.
- The advisor costs one model call (budget `max_calls`, `max_tokens`); its reasoning never reaches the client.
- Per-command permissions: the editor's `view` is a read and needs no approval; its other commands do.
