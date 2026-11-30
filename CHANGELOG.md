# LARIS Changelog

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Earlier releases and tags were removed on 2026-11-20;
this is the first release of the Rust generation. History lives in git.

## [Unreleased]

## [2.1.3] - 2026-11-30

### Fixed
- **Research gaps follow the whole process (T309):** an answer that tried to list gaps from memory, with no paper
  found or read, is sent back to search, read (one summary file per paper) and run the analysis before it is written.

## [2.1.2] - 2026-11-30

### Fixed
- **The research-gap tables are back (T308):** an answer that reached the step limit before its analysis was
  written without the tables of gaps; the server now reads the papers found and runs the analysis first.

## [2.1.1] - 2026-11-30

### Fixed
- **A refused direct chat still answers (T307):** when the browser refuses the direct call to the server (Chrome's
  local network access on a machine whose tailnet resolves the server to a private address), the web chat sends
  the same message through `/api/chat`.

## [2.1.0] - 2026-11-30

### Added
- **The web chat talks to the server directly (T306):** the browser sends a chat to `LARIS_SERVER_URL`, so an answer
  may think as long as it needs; Vercel's 300 s function limit cut longer answers through `/api/chat`. The server
  allows only the web origins in `LARIS_SERVER__CORS_ORIGINS` (`LARIS_CORS_ORIGINS` in Docker; exact origins, never
  `*`).

### Fixed
- **No empty answer (T305):** an answer that would end without text is asked once more without tools, and if it
  still writes nothing the server says so with the papers read; the web no longer shows "Máy chủ chưa trả về nội
  dung phản hồi". A research-gap step whose text is held keeps the stream alive, so a long analysis is not cut.

## [2.0.1] - 2026-11-30

### Changed
- **Browser actions wait 15 s (T304):** the Playwright container runs with `--timeout-action` from
  `LARIS_BROWSER_ACTION_MS` (default 15000); Playwright's 5 s cut a click whose next page was still loading.

## [2.0.0] - 2026-11-30 (not published: its release run was cancelled; 2.0.1 carries it)

### Changed (breaking)
- **Client tools and server tools (T298, ADR-027):** the tools follow Claude's split and names. Client tools on the
  user's machine: `str_replace_based_edit_tool` (view, create, str_replace, insert), `bash`, `memory` (`/memories`),
  plus `glob`, `grep`, `now`, `use_skill`. Server tools for every client: `web_search` (the deployment's SearXNG),
  `web_fetch` (honest `User-Agent` with a contact, robots.txt, pacing, cache, blocked domains), `paper_search`,
  `code_execution` (sandbox without network) and `advisor` (the served model reasoning over the conversation). The old
  names (`Read`, `Write`, `Edit`, `Bash`, `Glob`, `Grep`, `WebFetch`, `WebSearch`, `PaperSearch`, `save_memory`) are
  gone: permission rules such as `Read(...)` or `Bash(...)` must be written with the new names. Policy 2.6.0.

### Added
- **Semantic Scholar (T299):** `paper_search` asks Semantic Scholar first when the server holds its API key (Docker
  secret `semantic_scholar_key`), and OpenAlex otherwise or when it fails.
- **Playwright (T299-T301):** `web_fetch` reads pages built by scripts through a Playwright browser container; the
  `browser_*` tools run on the server for every client by default (one browser session per answer, every address
  checked), and a terminal may bring its own Playwright MCP browser instead.
- **Research gaps in the chat (T293-T297, T302):** the analysis inside the answer, a summary file per paper, every
  paper found is read, an answer never ends empty at the step limit, the paper's title as heading, a files panel and
  a clickable knowledge graph.
- The model is qualified (T292, D71).

### Fixed
- The Docker server starts with the server tools on (a `/tmp` tmpfs); browser pages reach the model whole (T303).

## [1.7.1] - 2026-11-27

### Added
- **Research-gap evaluation report:** `reports/research-gap/2026-11-27/` (Markdown and Word, in Vietnamese) measures the
  research-gap workflow (T272) on two topics of 18 papers each: concept tags, candidates before and after filtering
  with the reasons, the system against a closed-book and a RAG baseline on the same 8 papers (nonexistent citations,
  uncited claims, "nobody has done" claims), extraction precision and recall against an independent gold standard
  (201 and 183 items), a time split at 2024, the G2 conflict rule and a review of gap 5 (a false conflict), the
  ranking weights and the actual rankings, with the system's own reports as appendices. Tag precision, a team
  member's gold standard and expert 1–5 ratings are not done yet. The model stays NOT QUALIFIED. No code changed.

## [1.7.0] - 2026-11-27

### Changed
- **Math in answers (T291):** the web client typesets LaTeX in answers with KaTeX (`$…$`, `$$…$$`, `\(…\)`, `\[…\]`,
  a bare `\boxed{…}`), also while a reply streams, and no longer loses backslashes such as `\,` to Markdown escapes;
  the terminal client keeps math exactly as written in its own colour; the STEM answer line puts a LaTeX answer in
  `$…$`. New web dependencies: `remark-math`, `rehype-katex`, `katex` (one patched copy through `overrides`).

## [1.6.0] - 2026-11-27

### Changed
- **Precision of the main brain's checks (T283):** the write gate's contradiction search compares the subject of two
  statements first (a `term:` or `name |` label, a leading condition, or the words before the predicate), so contrasts
  such as sulfite and sulfate, Type I and Type II error or two CODATA constants no longer raise a Conflict; an opposite
  word counts only with the word it governs. The gate and the answer check share one quantifier and hedge rule (no
  `always` or `all` added, no `may` dropped) and one clause rule (every clause must be held by the source), so a
  strengthened claim or an appended unsupported clause is refused by both. On the T283 fixture false Conflicts fall
  from 22/22 to 4/22 with every real contradiction kept; a STEM snapshot rebuilt by the T277 procedure has 104
  Conflicts instead of 585 (`reports/brain/T283-check-precision.md`). Thresholds are unchanged; the deployed snapshot
  is still `stem-t277-2`.

### Added
- **STEM profile in the server (T284):** the harness of the frozen candidate (router, model-free solver, notes of the
  frozen snapshot, draft with a 56,000-token thinking budget on computable questions, conclusion of a cut reply,
  formalisation and solver check, self-consistency, review, notes check) is a stage of the `laris-server` pipeline
  (`laris-server::stem`, ADR-025 amendment A1). The web and the terminal client get it automatically for the first
  STEM question of a chat and list its steps; the benchmark runner sends its items to it (`harness --server`,
  `--server-bin`, `harness-parity`), under the same `configs/stem-benchmarks.json`. The model service serves the
  profile's deterministic steps as `stem_check` (not offered to the chat model); `laris-server stem run` runs the
  profile without HTTP. The model and the system are NOT QUALIFIED.

### Changed
- **One engine port (T278):** `LARIS_ENGINE_PORT` is set only in `docker/laris.env`; `docker/laris.sh` and
  `scripts/stem_benchmarks.py` both read it there. `LARIS_ENGINE_PORT=... docker/laris.sh up` never worked (the script
  ignores shell variables), the compose file no longer defaults to 38100, and `LARIS_STEM_ENGINE_URL` is gone.

### Added
- **Deterministic STEM solver (T276):** the model service offers the tool `solve_stem`, a structured problem answered
  without a model: algebra (evaluate, simplify, expand, factor, solve, systems), calculus (derivatives, integrals,
  limits, sums), linear algebra, number theory, unit conversion and dimensions, CODATA 2022 constants (NIST, with
  source and hash) and stoichiometry. Each answer says `verified` (re-checked by an independent route: mpmath values,
  numeric roots, quadrature, a second algorithm, plain-integer recounts, `sympy.physics.units`) or `proposal`. Input
  is parsed against a whitelist, never by `eval`; each call runs in a worker with time and memory ceilings
  (`model_service.solver_*`). `scripts/stem_benchmarks.py solver` runs the model-free path on the development splits.
  SymPy 1.14.0 and mpmath 1.3.0 are now in the `model` extra. Molar masses (`molar_mass`, and grams in
  `stoichiometry`, which also takes a known amount in grams) come from the CIAAW abridged standard atomic weights 2024.

- **STEM knowledge in the main brain (T277):** `scripts/acquire_openstax.py` fetches 18 OpenStax textbooks (CNXML only)
  at the commit where each was still CC BY 4.0 and checks licence and catalogue identity; `scripts/build_stem_brain.py`
  turns them and NIST's CODATA 2022 table into Sources (provenance in the text), Claims quoted from the books' own
  markup (glossary definitions, key concepts, key equations, boxed laws) and solver links for formulas, writes them
  through the gate (`laris-server brain import`), freezes the vault (`brain freeze`, one SHA-256 for the snapshot),
  scans it against every benchmark item (B6) and measures retrieval (`brain retrieve`). The gate takes a batch of
  Claims (`Gate::submit_claims`) and a Claim may name its solver run (`solver`, stored as `solver_ref`; lint checks it).

### Fixed
- The write gate's support check refused a statement identical to its quote when the quote held both words of an
  opposite pair ("below ... above"); it now refuses only a word whose opposite the quote says and which the quote never
  says itself. The contradiction search is unchanged.

### Security
- `url` 2.5.9 (RUSTSEC-2026-0592: stack overflow in `Url::origin()` on nested `blob:` URLs), vendored.

### Changed
- **One engine for chat and evaluation (T282):** the packaged server (`docker/laris.sh up`) serves Qwen3.5-4B in BF16
  from a vLLM server container (`vllm/vllm-openai:v0.34.0`, internal network, offline, weights read-only). The model
  service forwards chat to it (`ServedChat`) with the same reasoning split, tool calls, input budget and streaming as
  before, and its GPU queue counts the server's reservation (`LARIS_ENGINE_GPU_SHARE`, default 0.85). The model
  service image no longer carries `torch`. The STEM benchmark runner calls the same server
  (`LARIS_ENGINE_PORT=38100`, loopback only); `scripts/stem_benchmarks.py engine-up/engine-down` are gone.
  `model_service.chat_quantization` now defaults to `none` (BF16).

### Fixed
- With thinking on, reasoning that the chat template opens in the prompt no longer streams as answer text, also when a
  reply is cut off before `</think>`; a partial `<tool_call>` tag no longer reaches the chat body.

## [1.5.0] - 2026-11-21

### Added
- **Reading real papers:** a PDF the built-in reader cannot use (scan, unusual fonts) is read by `pdftotext`, then by
  `pdftoppm` + `tesseract` (`vault.ocr`; nothing hardcoded). `WebFetch` now reads PDF links. `ingest_document` and
  `WebFetch` report `read_by`; `ingest_document` also returns `origin` and `cite_as`.
- **`research-gap` workflow:** from PDFs, a folder or keywords to a paper register (`P1..Pn`), per-paper abstract,
  methods, limitations and future work, conflicts, and ranked research gaps with paper ids as evidence.

### Changed
- **VRAM on tool turns:** the model service bounds the prompt (`model_service.chat_max_input_tokens`, default 8192) by
  shortening old tool results, and returns GPU memory after every reply (`chat_release_cache`). The new peak is not yet
  measured.
- A repeated identical call is refused instead of ending the turn; the packaged server defaults to the 4B chat model.

## [1.4.1] - 2026-11-21

### Fixed
- The interface no longer draws the loop's own `too_many_calls` refusal as a failed tool.

### Changed
- A step may call as many tools as the model asks: `agent.maxToolCallsPerStep` now defaults to `0` (no limit), so several
  searches in parallel no longer fail with `too_many_calls`. Set a positive value to cap it again.

## [1.4.0] - 2026-11-21

### Added
- **Web tools and clock, built in:** `Now` (date, time, machine), `WebFetch` (reads a public page as text) and `WebSearch`
  (keyless search through a configurable HTML search page). They run in the client, read public addresses only, and
  refuse requests that carry a secret. Settings under `web`.
- **MCP mechanism:** the client starts the MCP servers named in `mcp.servers` inside the OS sandbox and offers their tools
  as `mcp__<server>__<tool>`; none is configured by default. `/mcp` shows what runs. Permission rules may end a tool name
  in `*` (`mcp__x__*`).

## [1.3.0] - 2026-11-21

### Changed
- `/usage`, `/context` and `/config` look like Claude Code's: progress bars for the session and the key, a context grid
  with a legend (used, free space, autocompact buffer), and an aligned, titled settings list.

## [1.2.0] - 2026-11-20

### Added
- **Automatic update, always on:** a release build checks its release address in the background, installs a newer
  signed release over the program, and shows a notice above the input box, at the right, when one is installed. `/restart`
  starts Laris again with the new version and goes on with the session. The release gains a signed `VERSION` file and a
  rolling `latest` release.

### Removed
- The setting `autoUpdates` (it was never read): updating is always on.

## [1.1.0] - 2026-11-20

### Added
- **Default slash commands:** `/usage` (tokens this session used, and the key's used, limit and left), `/context` (how
  full the context window is), `/model` (the models the server offers), `/config` (the session's settings) and
  `/export [file]` (the conversation as Markdown). The status line's `context N%` now comes from the usage the server
  reports after each answer.
- **`auto` permission mode, now the default:** the client reads, writes, creates and deletes files and runs commands
  without asking. Clearly destructive commands still ask: the calls that fit `permissions.autoAsk` (by default `sudo`,
  `su`, `doas`, recursive deletion of `/`, `~`, `$HOME` or a parent, `git push`, `git reset --hard`, `git clean`,
  `git branch -D`, `mkfs`, `dd`, `chmod -R`, `chown -R` and power commands). A list in the settings replaces the default
  one. `deny` and `ask` rules, `plan`, hooks, folder scope and the sandbox still apply. To keep asking first, set
  `permissions.defaultMode` to `default`. Available in `/mode`, Shift+Tab and `--permission-mode`.

### Changed
- **Client interface:** the input box is two rules with a `>` prompt (no side borders); the banner is two lines (name and
  version, folder); the status line shows model, context and tokens left (no mode, branch or sandbox); the server's
  working stages (checking, deciding, asking) are hidden unless one fails.

### Removed
- `/quit` (use `/exit`).

## [1.0.2] - 2026-11-20

### Added
- **Request pipeline in the server (ADR-025):** the compose stack runs the Prefilter, retrieval from the main brain, the
  rule decider, the evidence gate and answer assembly before and around the model. A covered question is answered from
  accepted claims without the model, an uncovered one abstains (`grounding=required`) or goes to the model
  (`optional`). Every stage is a setting (`LARIS_PIPELINE_*`, `LARIS_DECIDER_*`, `LARIS_BRAIN_*`). Protocol 2: the answer
  carries step events, the decision and the evidence list; the client shows the stages and the sources.
- `docker/smoke_test.sh` checks the pipeline; `scripts/server_eval.py` repeats the cognitive evaluation through the server.

### Fixed
- **Client display:** no flicker while typing or while a turn runs (one synchronised frame per redraw, a slower spinner
  that moves only while a turn runs); the spinner glyph is no longer one that terminals draw as a colour emoji. The
  banner is three plain lines.

### Notes
- An old client (protocol 1) gets 426 from this server. The model stays NOT QUALIFIED; the T243 reports are system
  measurements only. The gate and decider thresholds are untuned starting values.

## [1.0.1] - 2026-11-20

### Added
- **Zero-setup client:** the release is built with the server address compiled in (`LARIS_BUILD_DEFAULTS`, from the
  repository variable `LARIS_DEFAULT_SERVER_URL`), so a user installs the package, runs `laris` and enters a key. The
  address uses a publicly trusted certificate (Tailscale HTTPS), so no authority is pinned.
- **One command for the server:** `docker/laris.sh up | down | status | key`.
- **Release workflow** creates the GitHub release and publishes the npm package (`@ntdev204/laris`) when run with `publish`.

### Notes
- 1.0.0 was published first (GitHub release and npm) without the default address; 1.0.1 replaces it as the version to install.

## [1.0.0] - 2026-11-20

First release of LARIS as a Rust system. It stands alone and reads nothing from earlier generations.

### Added
- **System and server (Rust):** the terminal client (`laris`), the agent loop, harness and prompt layers, the policy gateway
  server (`laris-server`, PostgreSQL schema `laris2`), the sandbox, the evidence gate, retrieval, the vault and the
  protocol crates P1 (client-server) and P2 (server-model), with JSON schemas checked by `cargo xtask schema --check`.
- **Policy under an integrity lock:** `.laris/` (policy, prompts, rules, workflows, harness policy) covered by
  `integrity.toml`; refresh with `laris-server policy lock`.
- **Gates:** `cargo xtask spec | guard | scan | schema | security | bench`; the security suite covers 30 threats of the
  threat model (`docs/architecture/THREAT_MODEL.md`).
- **Distribution:** release profile (LTO, strip), `cargo xtask dist` (package, manifest, sign, verify), `install.sh`,
  `install.ps1` and an npm wrapper; every route checks a signature and a checksum. See `docs/guide/DISTRIBUTION.md`.
- **Model service (Python):** `laris-model serve` with scientific and scholarly tools and the chat backend; the model is
  an open-weight third-party LLM chosen by the owner (D48, `reports/verification/T228-open-llm-selection.md`).

- **Main brain (ADR-024):** knowledge notes with a certainty ladder, the single write gate, answer assembly from accepted
  claims with an outside-set check, the rule decider behind the loop's `Decider` seam, a decision dataset with a sealed
  held-out split and a decision network (inference in Rust). The network is **not promoted**: held-out gate N1 fails
  and N5 is not verified (`reports/brain/T171-decision-net-gates.json`); the rule decider decides.
- **Evaluation:** `cargo xtask decision-gates` and the cognitive evaluation (`reports/brain/T172-cognitive-evaluation.json`,
  system measurements, not a model qualification).
- **Chat model in the stack:** `docker/compose.chat.yaml` serves Qwen3.5-9B (8 bit, GPU) through the model service.

### Removed
- **Self-trained model (D48):** the encoder, tokenizer, training and evaluation code and data pipeline, with their
  commands, configs, documents and reports.

### Notes
- The model is **NOT QUALIFIED**: no capability is claimed without a measurement on a held-out gate (ADR-008).
- Verified before release: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` (886 tests, with PostgreSQL),
  `cargo deny check`, `cargo xtask spec|guard|scan|schema --check|security`.
