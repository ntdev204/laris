# LARIS — Plan 2: System, server and client (Rust)

Version 2.0.0-draft · 2026-11-13 · Implements [spec.md](../spec.md) sections 5.1, 5.2 and 7.1-7.7; tasks in
[task/2-system.md](../task/2-system.md).

## 1. How this programme works

- The system is built in its layers, **loop → harness → prompt** (phases 28-30). The server climbs the ladder
  **LLM → RAG → Agent → Agentic** (phases 31-34), each rung closed by an end-to-end scenario (SR-S9). The client
  follows once the model is finished (phase 35, after T118).
- Programme 1 has priority: phases 26-34 run while the next programme-1 task waits for the owner (spec section 2).
- One task, one feature branch cut from `main` (`feature/Txx-<slug>`), one session; report each step.
- A task ends with `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `cargo deny check`, the spec check
  and a merge into `main`. No dependency without the owner's approval (T119).
- Generation 2 does not depend on generation 1 (owner decision 2026-11-18). its branch `laris-v1` was removed (2026-11-20); nothing
  from it is reused or kept compatible.
- With the placeholder backend, scenarios prove mechanics only; capability claims wait for a qualified model.

## 2. Phases

### Phase 26 — Rust foundations
Goal: approved toolchain, recorded decisions, a workspace with CI.
Tasks: T119, T120, T121, T122
Exit criteria:
- Toolchain and crates approved; ADR-021 records D27-D43; `AGENTS.md` updated with the owner's approval.
- Empty workspace green in CI (fmt, clippy, test, deny, spec, no-training guard); threat model written.

### Phase 27 — Protocol and shared libraries
Goal: one schema source and the libraries both binaries use.
Tasks: T123, T124, T125, T126, T127
Exit criteria:
- The committed SSE fixtures and Ink scenarios validate against the Rust types.
- The fixture vault yields the recorded index; writer property tests pass.

### Phase 28 — System: loop
Goal: the state machine runs headless with a scripted model and records everything.
Tasks: T128, T129, T130, T131
Exit criteria:
- Replay from the event log is byte-identical; translated Agentic scenarios pass with a scripted model and decider.

### Phase 29 — System: harness
Goal: tools, policy, sandbox, evidence and learning data around the loop.
Tasks: T132, T133, T134, T135, T214, T136, T137, T138
Exit criteria:
- Tool, permission, hook, sandbox (three platforms; Windows and macOS runs are T214), redaction, evidence and learning-data tests pass.

### Phase 30 — System: prompt
Goal: the prompt layer and the model-free evaluation runner.
Tasks: T139, T140
Exit criteria:
- Layer contract test (loop → harness → prompt) passes; pinned items survive compaction; the evaluation runner replays
  golden and Agentic scenarios in one command.

### Phase 31 — Server: LLM
Goal: `laris-server` serves chat through the model service with keys, quotas and storage.
Tasks: T141, T142, T143, T144
Exit criteria:
- Status-code, quota and storage tests pass; a fresh database gets every migration; the LLM-rung scenario passes.

### Phase 32 — Server: RAG
Goal: grounded answers from workspace retrieval and the system brain.
Tasks: T145, T146, T215, T217, T147, T148
Exit criteria:
- Retrieval matches the recorded expectations; confidentiality suite passes; brain navigation within budget; the RAG-rung
  scenario passes with the evidence gate.

### Phase 33 — Server: Agent
Goal: local and remote tools end to end.
Tasks: T149, T150, T151
Exit criteria:
- Scientific remote tools reproduce the extraction results; traces hold no content; the Agent-rung scenario passes.

### Phase 34 — Server: Agentic
Goal: the full ladder on the deployed stack.
Tasks: T152, T153, T154
Exit criteria:
- The Agentic-rung suite passes against the compose stack; deployment smoke test passes; security suite and
  performance budgets pass.

### Phase 35 — Client (after the model is finished)
Goal: `laris` works like Claude Code and installs in one command.
Tasks: T155, T156, T157, T158, T159
Exit criteria:
- Golden scenarios pass through the interface; owner screenshot review; one-command install per platform.

### Phase 36 — Acceptance and release 1.0.0
Goal: the Rust system replaces the Python one.
Tasks: T160, T161
Exit criteria:
- Acceptance checklist complete; release 1.0.0 merged with the owner's authorisation.

### Phase 45 — One-command server and zero-setup client
Goal: the owner starts and stops the server with one command and a user enters only a key.
Tasks: T236
Exit criteria:
- `docker/laris.sh` runs the stack; the client release carries its server address; release 1.0.1 is published.

### Phase 46 — Full-screen terminal interface
Goal: the client fills the terminal like `vim` and keeps the history of a session.
Tasks: T237
Exit criteria:
- Full-screen layout, scrolling and restore on exit are tested in an emulator; a resumed session shows its history; the owner approves on Windows.

### Phase 47 — Request pipeline in the server
Goal: a request is checked, filtered, grounded and decided in the server before the model is asked.
Tasks: T238, T239, T240, T241, T242, T243
Exit criteria:
- ADR-025 accepted; the server runs the Prefilter, retrieval, brain decider and evidence gate; the client shows the stages; the smoke test and the cognitive evaluation pass through the server. The model stays NOT QUALIFIED.

### Phase 48 — Client fixes found in use
Goal: what the owner meets in daily use of the client is fixed and released.
Tasks: T244
Exit criteria:
- The fix is released and the owner confirms it on Windows.

### Phase 49 — The Laris model family
Goal: CANCELLED 2026-11-24 (ADR-026 amendment A1, D66). The client showed the current model and a choice between Laris Optimus and Laris Megatron; the handover ships one light model.
Tasks: T245, T246, T247, T248
Exit criteria:
- ADR-026 accepted; the server serves the named models with per-role access and a VRAM budget; the client shows the model and role in its banner and switches with `/model`; both models are measured and reported as system measurements. The names are not qualifications.

### Phase 50 — Auto permission mode
Goal: the client works without approval prompts by default, and still asks before clearly destructive commands.
Tasks: T249
Exit criteria:
- `auto` exists in every place a mode is named, is the default, and is covered by mode tests; the guard list is configuration.


### Phase 51 — Client interface refresh
Goal: the client looks and works like the familiar terminal assistants: a plain input box, a quiet status line, no internal stages, and the usual informational slash commands.
Tasks: T250
Exit criteria:
- The input box is two rules and a `>` prompt; the banner is two lines; the status line shows model, context and tokens left; pipeline stages are hidden unless one fails; `/quit` is gone; `/usage`, `/context`, `/model`, `/config` and `/export` exist and are covered by tests; the status line's context figure comes from real usage.

### Phase 52 — Automatic update
Goal: the client keeps itself current without the user doing anything, and says so when a restart will apply it.
Tasks: T251
Exit criteria:
- The interface checks the release address in the background, installs a newer signed release over the program, and shows a notice above the input box at the right until `/restart` applies it; a bad signature, list or archive is never installed; covered by tests.

### Phase 53 — Informational panels like the familiar assistants
Goal: `/usage`, `/context` and `/config` read like the familiar terminal assistants: bars, a context grid and aligned lists.
Tasks: T252
Exit criteria:
- The three commands show their panels as described in T252; tests and the Rust task checks pass.

### Phase 54 — MCP tools and web search
Goal: the client can reach the web through MCP servers, confined and asked about like every other tool.
Tasks: T253, T254, T255, T256, T257
Exit criteria:
- SR-H16 and SR-H17 hold: the MCP bridge (no default servers), the web tools and the clock, `/mcp`, the `*` rule form and the guide are built and tested; the real network is tried by the owner on a networked machine.

### Phase 55 — Browser chat
Goal: a browser client for the existing LARIS chat gateway, with a conversation sidebar and text attachments.
Tasks: T258, T259, T260
Exit criteria:
- SR-C7 holds through the Next.js app and the current P1 protocol.
- The production build, P1 fixture tests and browser smoke check pass.
- A blocked search or a repeated call no longer ends a turn without an answer (T259); the packaged server runs the 4B chat model (T260).

### Phase 56 — Reading papers for research gaps
Goal: the chat can read real papers (text, scanned or fetched), stay inside the VRAM it had for plain chat, and work as a research-gap finder.
Tasks: T261, T262, T263, T264, T265, T266, T267, T268, T269, T270, T271, T272, T273
Exit criteria:
- A scanned or oddly encoded PDF, from disk or from `WebFetch`, is read by OCR when the programs are installed (T261).
- A tool turn is bounded by an input-token budget and returns its GPU memory after the reply (T262); the new peak is the owner's to measure.
- The research-gap workflow tags every extracted field and every gap with a paper id (T263).
- MarkItDown is an optional first reader that gives section-structured Markdown (T264).
- A workflow is reached when the user's message contains one of its trigger phrases (T265).
- Papers are found through a keyless scholarly index that does not ask for a check, and only addresses a result gave are read (T266).
- A small model's loose arguments, repeated calls and calls outside the workflow end in an answer, not an empty stop (T268).
- Fitting a long tool turn into the input budget keeps the user's question and the last call (T269).
- A paper is read from an open archive before a publisher's page that refuses programs (T270).
- Every client tool answers with data when its first source refuses a program; the terminal client draws no tool call and no tool error; a repeated call gets its earlier result, and a loop notice keeps the turn's results and is never taken for a new question (T271).
- The research-gap analysis runs in the Rust system with every intermediate result kept, its rules, conflict check and ranking written down and configured, and is measured against three baselines, a gold standard and people's judgements (T272).
- The web client, which has no folder and no tools, gets research done on the server: the server searches the works index and the web, reads the papers (attached PDFs included), runs the research-gap analysis on them and shows each step and source, as Claude's server tools do; the server alone gets a route out, and only to public addresses (T273).

### Phase 59 — STEM evaluation profile in the server
Goal: the STEM router and harness measured in T278 run inside the server pipeline, so the deployed system is the one
measured. Owner direction 2026-11-23 (T278).
Tasks: T284
Exit criteria:
- The server's evaluation profile and the Python harness of T278 agree on development items within engine variance;
  network tools are off in the profile. The system stays NOT QUALIFIED until B1-B6 pass (ADR-026).
Status: done 2026-11-27 (T284): same route 64/64 and same answer 61/64 on development items, McNemar p = 1.0
(`reports/benchmarks/T284-server-profile.md`); chat from the web and the terminal client is answered by the same
profile (D69, ADR-025 amendment A1).

### Phase 60 — Math in answers
Goal: an answer written in Markdown with LaTeX reads as mathematics in the web client and keeps its LaTeX intact in the
terminal client. Owner direction 2026-11-27 (T291, D70).
Tasks: T291
Exit criteria:
- The web client typesets `$…$`, `$$…$$`, `\(…\)`, `\[…\]` and a bare `\boxed{…}` in finished and streaming replies;
  no backslash is lost to Markdown escapes; code stays as written; KaTeX runs without `trust`.
- The terminal client shows math spans verbatim in their own style; prices such as `$5 and $10` stay text.
- The STEM answer line puts a LaTeX answer in math (`server_profile.chat.answer_math`, `math_marks`); the harness
  configuration hash is unchanged.
Status: done 2026-11-27 (T291).

### Phase 62 — Chat redesign, research gaps in the chat, answers in full
Goal: a clean, minimal web chat in which every table and gap of a research-gap answer is shown inside that answer, and
answers to substantive questions are complete. Owner direction 2026-11-30 (T293, D72).
Tasks: T293
Exit criteria:
- The server sends the analysis behind a gap report as `laris.gap_analysis`; the web client shows it in the answer
  (ranked gaps with evidence, papers, items, conflicts, candidates, audit, report) and stores it with the chat.
- The sidebar has no shared research-gap entry; the layout works on desktop and mobile widths, light and dark.
- Policy 2.1.0 asks for complete, structured answers and puts deliverables in the chat; the lock is refreshed.
Status: done 2026-11-30 (T293).

### Phase 63 — No limit on the papers of a research-gap answer
Goal: a research-gap answer reads every relevant paper its searches find instead of stopping at a fixed count. Owner
direction 2026-11-30 (T294, D73).
Tasks: T294, T295, T296, T297
Exit criteria:
- Each paper read is summarised from its abstract, introduction, results, limitations and future work into `Pn.md`;
  the summary replaces the paper's text in the conversation; attached papers are read first; the analysis gives the
  model every summary again; the web client shows and downloads the summaries (T295, D74).
- An answer that reaches the step limit still ends with text: one last step without tools (T296, D75).
- A research-gap answer never ends before its analysis: every paper found is read and the analysis call is forced;
  the chat shows the concept map, the knowledge links and the ranking breakdown like the run page (T297, D76).
- No server count stops the collection: search and read calls and the early analysis prompt are off by default (0).
- The `research-gap` workflow asks for every relevant paper and new searches while they bring new papers; a workflow
  may declare no step limit (`max_steps = 0`).
- The prompt budget is the whole context the reply leaves.
Status: done 2026-11-30 (T294, T295, T296, T297).

### Phase 64 — Client tools and server tools
Goal: the tools follow Claude's split: client tools on the user's machine, server tools on the server for every
client. Owner direction 2026-11-30 (T298, D77, ADR-027), for the study of system design.
Tasks: T298, T299, T300, T301
Exit criteria:
- `paper_search` uses Semantic Scholar with the server's key, OpenAlex otherwise; pages built by scripts are read
  through a Playwright browser container (T299, D78).
- The terminal's `browser_*` run on a real Playwright MCP in the sandbox (T300).
- `browser_*` are a server tool by default: every client gets the server's browser, one session per answer (T301,
  D79).
- Client: `str_replace_based_edit_tool`, `bash`, `memory` (`/memories`), `browser_*` over an MCP browser server.
- Server: `web_search` through SearXNG JSON, `web_fetch` polite (agent with contact, robots.txt, pacing, cache,
  blocked domains), `paper_search`, `code_execution` in the sandbox without network, `advisor` from the served model.
- The old names are gone from code, policy (2.4.0, lock refreshed), web client and tests.

### Phase 65 — Research-gap view: paper title, files panel, knowledge graph
Goal: the research-gap answer reads like a workspace on its papers. Owner direction 2026-11-30 (T302, D80).
Tasks: T302, T303, T304, T305, T306, T307, T308, T309
Exit criteria:
- The Docker server starts with the server tools on (a `/tmp` tmpfs) and the browser hands the model whole pages;
  the web chat names the browser's steps (T303).
- The analysis in the answer is headed by the title of the paper read.
- A panel on the right lists the uploaded files and the files the system wrote; each opens in a preview and downloads.
- The knowledge links are a clickable graph of neurons (papers and concepts), the table still available.
- The answer has no "Not read" section; policy 2.6.0, lock refreshed.
Status: done 2026-11-30 (T302).
