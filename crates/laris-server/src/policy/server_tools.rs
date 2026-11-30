//! Server tools (T273, T298): the tools the server runs itself inside the answer's tool loop, for every client, as
//! Claude's server tools are run by the platform. After Claude's: `web_search`, `web_fetch`, `code_execution` and
//! `advisor`; the custom `paper_search` beside them.
//!
//! * The web tools are `laris_tools`' server web tools over a registry that holds nothing else: no file, shell or
//!   memory tool can be reached. Every address goes through the public-only [`WebClient`] (an address that points to
//!   this machine or its network is refused, redirects included) and the [`Polite`] transport: an honest
//!   `User-Agent`, each site's `robots.txt`, one request at a time per site, a cache.
//! * `code_execution` runs Python or a shell script in a folder of its own for the answer, inside the OS sandbox
//!   with no network. Without a sandbox on the server it is not offered: code never runs unconfined here.
//! * `advisor` is run by the gateway (it needs the conversation and the model): see [`ADVISOR_SCHEMA`].
//!
//! A call runs on a blocking thread; its result goes back to the model, cut to a budget, and a short record of it
//! (tool, query or address, outcome, sources) goes to the client so it can show what was done.

use super::render::ServerBrowser;
use laris_model_client::{WebClient, WebOptions};
use laris_protocol::chat::ToolSchema;
use laris_sandbox::{Policy as SandboxPolicy, Sandbox};
use laris_tools::names::{ADVISOR, BROWSER_PREFIX, CODE_EXECUTION, PAPER_SEARCH, WEB_FETCH};
use laris_tools::{
    Context, Page, PageRenderer, Polite, PoliteSettings, Registry, ToolError, WebTransport,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

/// The tools the server may run for a client (T298).
pub const SERVER_TOOLS: [&str; 5] = laris_tools::names::SERVER_TOOLS;

/// The research-gap analysis over the papers read in one answer (laris-gap, rules G1–G4).
pub const GAP_TOOL: &str = "analyze_research_gaps";

/// Longest text of one fetched document kept for the analysis.
const DOCUMENT_CHARS: u64 = 200_000;

/// Settings of the server tools, from `LARIS_SERVER__SERVER_TOOLS*` and `LARIS_SERVER__WEB_*` variables.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerToolSettings {
    /// Offer the tools at all.
    pub enabled: bool,
    /// Most calls in one answer; 0 for no limit (T294).
    pub max_calls: usize,
    /// Most characters of one result given to the model.
    pub result_chars: usize,
    /// Papers registered after which the model is told to run the research-gap analysis; 0 never tells it (T294).
    pub gap_papers: usize,
    /// Word overlap (token F1) of two titles above which two documents are one paper (an archive's and a
    /// publisher's copy).
    pub same_title: f64,
    /// Addresses, limits and agent of the web tools.
    pub web: laris_config::settings::Web,
    /// The code execution tool.
    pub code: CodeSettings,
    /// The advisor tool.
    pub advisor: AdvisorSettings,
    /// Semantic Scholar's API key for `paper_search` (T299).
    pub paper_key: Option<Secret>,
    /// The browser on the server (T301).
    pub browser: BrowserSettings,
}

/// The `browser_*` tools on the server, from `LARIS_SERVER__BROWSER*` variables (T301). They drive the Playwright
/// browser at `web.render_url`, one session per answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserSettings {
    /// Offer them (off by default; the Docker deployment turns them on).
    pub enabled: bool,
    /// Answers that may hold a browser session at once.
    pub max_sessions: usize,
    /// Most characters of one browser result given to the model: a page's snapshot is the model's view of the
    /// page, longer than a search result (T303).
    pub result_chars: usize,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_sessions: 4,
            result_chars: 16_000,
        }
    }
}

/// A secret value: never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(<hidden>)")
    }
}

impl Default for ServerToolSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_calls: 12,
            result_chars: 12_000,
            gap_papers: 4,
            same_title: 0.9,
            web: laris_config::settings::Web::default(),
            code: CodeSettings::default(),
            advisor: AdvisorSettings::default(),
            paper_key: None,
            browser: BrowserSettings::default(),
        }
    }
}

/// `code_execution`, from `LARIS_SERVER__CODE_EXECUTION*` variables.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeSettings {
    /// Offer it (off by default).
    pub enabled: bool,
    /// Seconds one run may take.
    pub timeout_seconds: f64,
    /// Characters of output kept.
    pub output_chars: u32,
    /// The Python program.
    pub python: String,
    /// The sandbox helper (`laris-sandbox-helper`); `None` looks for it beside the server and in
    /// `LARIS_SANDBOX_HELPER`.
    pub sandbox_helper: Option<PathBuf>,
}

impl Default for CodeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_seconds: 30.0,
            output_chars: 20_000,
            python: "python3".to_owned(),
            sandbox_helper: None,
        }
    }
}

/// `advisor`, from `LARIS_SERVER__ADVISOR*` variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvisorSettings {
    /// Offer it (off by default; it also needs `.laris/prompts/advisor.md`).
    pub enabled: bool,
    /// Most calls in one answer; further calls are told so and the answer goes on without advice.
    pub max_calls: usize,
    /// Most tokens of one piece of advice.
    pub max_tokens: usize,
    /// Most characters of the conversation the advisor reads (its end is kept).
    pub transcript_chars: usize,
    /// Ask the model for its reasoning mode (`chat_template_kwargs.enable_thinking`).
    pub thinking: bool,
}

impl Default for AdvisorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_calls: 3,
            max_tokens: 2_048,
            transcript_chars: 24_000,
            thinking: true,
        }
    }
}

/// The schema of `code_execution`.
fn code_schema() -> ToolSchema {
    serde_json::from_value(json!({
        "type": "function",
        "function": {
            "name": CODE_EXECUTION,
            "description": "Run Python or a shell script on the server, in a folder kept for this answer, without \
                network access. Use it to calculate, check a result or analyse data given in the conversation. \
                Returns the output (standard error joined) and the exit code. Files written stay for the next \
                call of the same answer.",
            "parameters": {
                "type": "object",
                "properties": {
                    "language": {"type": "string", "enum": ["python", "bash"]},
                    "code": {"type": "string", "description": "The program"}
                },
                "required": ["language", "code"],
                "additionalProperties": false
            }
        }
    }))
    .expect("the schema is valid")
}

/// The schema of `advisor`: no input; the server gives the advisor the whole conversation (as Claude's).
pub static ADVISOR_SCHEMA: std::sync::LazyLock<ToolSchema> = std::sync::LazyLock::new(|| {
    serde_json::from_value(json!({
        "type": "function",
        "function": {
            "name": ADVISOR,
            "description": "Ask an advisor for a plan or a course correction. It reads the whole conversation, \
                your tool calls and their results included, thinks it through and answers with advice; then go \
                on with the task. Call it before a long task, when you are stuck, or before you give a final \
                answer you are unsure of. It takes no input.",
            "parameters": {"type": "object", "properties": {}, "additionalProperties": false}
        }
    }))
    .expect("the schema is valid")
});

/// What one call gave: the text for the model and the record for the client.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// The result as the model reads it.
    pub text: String,
    /// `{name, input, ok, error, sources: [{title, url}]}`.
    pub record: Value,
    /// A document read in full (`web_fetch`).
    pub document: Option<Document>,
}

/// A document the server read: a fetched page or PDF, or a file the user attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// Address or file name.
    pub origin: String,
    /// Title, when known.
    pub title: String,
    /// The text.
    pub text: String,
    /// How the text was obtained (`text_layer`, `html`, `attachment`, ...).
    pub read_by: String,
}

/// The papers of one answer, with the extraction record of each once it is made.
#[derive(Debug, Default)]
pub struct Library {
    /// Papers in the order they were read: `P1`, `P2`, ...
    pub papers: Vec<laris_gap::Paper>,
    /// Records by paper id.
    pub records: std::collections::BTreeMap<String, Result<laris_gap::Record, String>>,
    /// The Markdown summary of each paper read (`Pn.md`, T295), by paper id.
    pub summaries: std::collections::BTreeMap<String, String>,
    years: std::collections::HashMap<String, u32>,
    titles: std::collections::HashMap<String, String>,
}

impl Library {
    /// Keeps the years and titles a search result gave, so a paper fetched from its address gets them (a PDF
    /// often has no title of its own).
    pub fn note_years(&mut self, record: &Value) {
        for s in record["sources"].as_array().into_iter().flatten() {
            let Some(url) = s["url"].as_str() else {
                continue;
            };
            if let Some(year) = s["year"].as_u64() {
                self.years
                    .insert(url.to_owned(), u32::try_from(year).unwrap_or_default());
            }
            if let Some(title) = s["title"].as_str().filter(|t| *t != url) {
                self.titles.insert(url.to_owned(), title.to_owned());
            }
        }
    }

    /// Registers `doc` and returns its new id, or `None` when it is already in (same address, or a title whose
    /// word overlap with one already in is `same_title` or more) or too short to be a paper.
    pub fn add(&mut self, mut doc: Document, same_title: f64) -> Option<String> {
        if let Some(known) = self.titles.get(&doc.origin) {
            // the works index's title is the paper's; a PDF's own is often a file name or empty
            doc.title.clone_from(known);
        }
        if doc.text.split_whitespace().count() < 200
            || self.known(&doc.origin, &doc.title, same_title)
        {
            return None;
        }
        let id = format!("P{}", self.papers.len() + 1);
        let title = if doc.title.trim().is_empty() {
            doc.origin.clone()
        } else {
            doc.title.trim().to_owned()
        };
        self.papers.push(laris_gap::Paper {
            id: id.clone(),
            title,
            year: self.years.get(&doc.origin).copied(),
            origin: doc.origin,
            read_by: doc.read_by,
            text: doc.text,
        });
        Some(id)
    }

    /// Whether a paper at `origin` titled `title` is already in: the same address, the same arXiv id (an attached
    /// `2401.00396v2.pdf` and an address ending in `2401.00396` are one paper, T297) or a title whose word overlap is `same_title` or more.
    pub fn known(&self, origin: &str, title: &str, same_title: f64) -> bool {
        let title = self.titles.get(origin).map_or(title, String::as_str).trim();
        let arxiv = arxiv_id(origin);
        self.papers.iter().any(|p| {
            p.origin == origin
                || (arxiv.is_some() && arxiv_id(&p.origin) == arxiv)
                || (!title.is_empty() && laris_gap::text::token_f1(&p.title, title) >= same_title)
        })
    }

    /// The papers the searches of this answer found (`paper_search` sources, in order) that are not read yet (T297).
    pub fn unread(&self, records: &[Value], same_title: f64) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for r in records.iter().filter(|r| r["name"] == PAPER_SEARCH) {
            for s in r["sources"].as_array().into_iter().flatten() {
                let Some(url) = s["url"].as_str().filter(|u| u.starts_with("http")) else {
                    continue;
                };
                let title = s["title"].as_str().unwrap_or_default();
                let fetched = records
                    .iter()
                    .any(|f| f["name"] == WEB_FETCH && f["input"] == url);
                let twice = out
                    .iter()
                    .any(|u| u == url || (arxiv_id(url).is_some() && arxiv_id(u) == arxiv_id(url)));
                if !fetched && !twice && !self.known(url, title, same_title) {
                    out.push(url.to_owned());
                }
            }
        }
        out
    }

    /// The papers that have no record yet.
    pub fn unextracted(&self) -> Vec<laris_gap::Paper> {
        self.papers
            .iter()
            .filter(|p| !self.records.contains_key(&p.id))
            .cloned()
            .collect()
    }
}

/// The arXiv id in an address or file name (`2401.00396` of `.../pdf/2401.00396v2` or `2401.00396v2.pdf`), whatever the site.
pub fn arxiv_id(text: &str) -> Option<String> {
    let b = text.as_bytes();
    (0..b.len().saturating_sub(8)).find_map(|i| {
        let digits =
            |r: std::ops::Range<usize>| r.clone().all(|j| b.get(j).is_some_and(u8::is_ascii_digit));
        let before = i == 0 || !b[i - 1].is_ascii_digit();
        if !before || !digits(i..i + 4) || b.get(i + 4) != Some(&b'.') {
            return None;
        }
        let n = (i + 5..b.len())
            .take_while(|&j| b[j].is_ascii_digit())
            .count();
        (4..=5).contains(&n).then(|| text[i..i + 5 + n].to_owned())
    })
}

/// The schema of [`GAP_TOOL`].
pub fn gap_schema() -> ToolSchema {
    let terms = json!({"type": "object", "additionalProperties": {"type": "array", "items": {"type": "string"}}});
    serde_json::from_value(json!({
        "type": "function",
        "function": {
            "name": GAP_TOOL,
            "description": "Finds research gaps in the papers read in this answer (every web_fetch of a paper and \
                every attached file is registered as P1, P2, ...). It extracts each paper's own limitations and \
                future work with quotations checked against the text, tags them with your concepts and applies the \
                rules G1-G4 (shared limitation, unresolved conflict, unexplored combination, stated future work). \
                Give 2 to 8 concepts per facet, each with the words that mark it in the papers. Returns the report: \
                give it to the user as it is, with its paper ids and quotations; do not add papers or quotations.",
            "parameters": {
                "type": "object",
                "properties": {
                    "question": {"type": "string", "description": "The research question, in English."},
                    "concepts": {
                        "type": "object",
                        "description": "{\"method\": {\"Concept name\": [\"term\", ...]}, \"setting\": {...}, \"issue\": {...}}",
                        "properties": {"method": terms, "setting": terms, "issue": terms},
                        "required": ["method", "setting", "issue"]
                    }
                },
                "required": ["question", "concepts"]
            }
        }
    }))
    .expect("the schema is valid")
}

/// The topic of a [`GAP_TOOL`] call, checked: three facets, each with named concepts that have terms.
pub fn topic_from(
    args: &Value,
    settings: &laris_gap::Settings,
) -> Result<laris_gap::Topic, String> {
    let question = args["question"].as_str().unwrap_or_default().trim();
    if question.is_empty() {
        return Err("`question` is empty".into());
    }
    let mut concepts = std::collections::BTreeMap::new();
    for facet in ["method", "setting", "issue"] {
        let mut named = std::collections::BTreeMap::new();
        for (name, terms) in args["concepts"][facet].as_object().into_iter().flatten() {
            let terms: Vec<String> = terms
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|t| t.trim().to_lowercase())
                .filter(|t| t.chars().count() >= 2)
                .collect();
            if !terms.is_empty() && !name.trim().is_empty() {
                named.insert(name.trim().to_owned(), terms);
            }
        }
        if named.is_empty() {
            return Err(format!(
                "no `{facet}` concept with terms; give `concepts` as {{\"method\": {{\"Name\": [\"term\", ...]}}, \"setting\": {{...}}, \"issue\": {{...}}}}"
            ));
        }
        concepts.insert(facet.to_owned(), named);
    }
    Ok(laris_gap::Topic {
        id: "chat".into(),
        title: question.to_owned(),
        question: question.to_owned(),
        cutoff_year: None,
        concepts,
        conflict: settings.conflict.clone(),
    })
}

/// The server tools of a running server.
pub struct ServerTools {
    settings: ServerToolSettings,
    /// The network of the web tools, polite, shared by every answer (its cache and its turns per site).
    web: Arc<dyn WebTransport>,
    /// The network of the search API alone (its host trusted).
    search_web: Option<Arc<dyn WebTransport>>,
    /// The browser for pages built by scripts.
    renderer: Option<Arc<dyn PageRenderer>>,
    schemas: Vec<ToolSchema>,
    /// The sandbox `code_execution` runs in; `None` leaves the tool out.
    sandbox: Option<Arc<Sandbox>>,
    root: PathBuf,
    /// The browser session of each answer that opened one (T301).
    browsers: Arc<Mutex<HashMap<String, Arc<Mutex<ServerBrowser>>>>>,
}

/// Lets the sync tools use the async client from a blocking thread of the runtime.
struct Bridge {
    client: WebClient,
}

impl WebTransport for Bridge {
    fn get(&self, url: &str, accept: &str) -> Result<Page, ToolError> {
        self.get_with(url, accept, &[])
    }

    fn get_with(
        &self,
        url: &str,
        accept: &str,
        headers: &[(String, String)],
    ) -> Result<Page, ToolError> {
        let handle = tokio::runtime::Handle::try_current()
            .map_err(|_| ToolError::new("web_unavailable", "no runtime for the web client"))?;
        let page = handle
            .block_on(self.client.get_with(url, accept, headers))
            .map_err(|e| ToolError::new(e.code, e.message))?;
        Ok(Page {
            status: page.status,
            url: page.url,
            content_type: page.content_type,
            body: page.body,
            truncated: page.truncated,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The host of an address, for the search API (`http://searxng:8080/search` → `searxng`).
fn reqwest_host(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// The polite settings of the web settings.
fn polite(web: &laris_config::settings::Web) -> PoliteSettings {
    PoliteSettings {
        respect_robots: web.respect_robots,
        robots_agent: web.robots_agent.clone(),
        host_interval: Duration::from_millis(web.host_interval_ms),
        cache_ttl: Duration::from_secs(web.cache_seconds),
        cache_entries: usize::try_from(web.cache_entries).unwrap_or(usize::MAX),
    }
}

impl ServerTools {
    /// The tools of `settings`, or `None` when they are off.
    pub fn new(settings: ServerToolSettings) -> Result<Option<Self>, String> {
        if !settings.enabled {
            return Ok(None);
        }
        let options = |trusted_hosts: Vec<String>| WebOptions {
            timeout: Duration::from_secs(settings.web.timeout_seconds.max(1)),
            max_bytes: usize::try_from(settings.web.max_bytes).unwrap_or(usize::MAX),
            max_redirects: settings.web.max_redirects,
            user_agent: settings.web.agent(),
            trusted_hosts,
        };
        let client =
            WebClient::new(options(Vec::new())).map_err(|e| format!("server tools: {e:?}"))?;
        let web: Arc<dyn WebTransport> = Arc::new(Polite::new(
            Arc::new(Bridge { client }),
            polite(&settings.web),
        ));
        // the search API is the deployment's own (a SearXNG container on its network): its one host is trusted,
        // for searches alone; every page the model reads still goes through the public-only client above
        let search_host = reqwest_host(&settings.web.search_url);
        let search_web: Option<Arc<dyn WebTransport>> = match search_host {
            Some(host) => {
                let client = WebClient::new(options(vec![host]))
                    .map_err(|e| format!("server tools: {e:?}"))?;
                Some(Arc::new(Polite::new(
                    Arc::new(Bridge { client }),
                    polite(&settings.web),
                )))
            }
            None => None,
        };
        let root = std::env::temp_dir().join(format!("laris-server-tools-{}", std::process::id()));
        // the schemas once, from a registry that is never called
        let ctx = Self::context(&settings, &root)?;
        let ctx = ctx.with_web(Arc::new(Refuse));
        let mut schemas: Vec<ToolSchema> = Registry::server_web(ctx)
            .schemas()
            .into_iter()
            .filter(|s| SERVER_TOOLS.contains(&s.function.name.as_str()))
            .collect();
        // code runs only confined: no network, writes in its own folder alone
        let sandbox = if settings.code.enabled {
            std::fs::create_dir_all(&root).map_err(|e| format!("server tools: {e}"))?;
            match Sandbox::detect(
                SandboxPolicy::workspace([root.clone()]).with_network(false),
                settings.code.sandbox_helper.clone(),
            ) {
                Ok(sandbox) => {
                    schemas.push(code_schema());
                    Some(Arc::new(sandbox))
                }
                Err(e) => {
                    eprintln!(
                        "laris-server: code_execution is not offered: no sandbox on this server ({e})"
                    );
                    None
                }
            }
        } else {
            None
        };
        if settings.advisor.enabled {
            schemas.push(ADVISOR_SCHEMA.clone());
        }
        // the browser on the server, for every client (T301): the same Playwright container
        if settings.browser.enabled {
            if settings.web.render_url.trim().is_empty() {
                eprintln!(
                    "laris-server: the browser tools are not offered: LARIS_SERVER__WEB_RENDER_URL is not set"
                );
            } else {
                schemas.extend(super::render::browser_schemas());
            }
        }
        // pages built by scripts: a Playwright browser in its own container (T299)
        let renderer: Option<Arc<dyn PageRenderer>> = if settings.web.render_url.trim().is_empty() {
            None
        } else {
            Some(Arc::new(super::render::PlaywrightRenderer::new(
                &settings.web.render_url,
                Duration::from_secs(settings.web.timeout_seconds.max(1) * 3),
                usize::try_from(DOCUMENT_CHARS).unwrap_or(usize::MAX),
            )?))
        };
        Ok(Some(Self {
            settings,
            web,
            renderer,
            search_web,
            schemas,
            sandbox,
            root,
            browsers: Arc::new(Mutex::new(HashMap::new())),
        }))
    }

    fn context(settings: &ServerToolSettings, root: &std::path::Path) -> Result<Context, String> {
        let mut all = laris_config::settings::Settings {
            web: laris_config::settings::Web {
                enabled: true,
                ..settings.web.clone()
            },
            ..Default::default()
        };
        // the registry keeps whole documents; what the model reads is cut in `outcome`
        all.tools.result_max_chars = u32::try_from(DOCUMENT_CHARS * 2).unwrap_or(u32::MAX);
        all.tools.bash_default_timeout_seconds = settings.code.timeout_seconds;
        all.tools.bash_max_timeout_seconds = settings.code.timeout_seconds;
        all.tools.bash_output_max_chars = settings.code.output_chars;
        // the server image has no PDF programs: the built-in reader only
        all.vault.ocr.enabled = false;
        std::fs::create_dir_all(root).map_err(|e| format!("server tools: {e}"))?;
        Context::new(root, &all).map_err(|e| format!("server tools: {}", e.message))
    }

    /// The schemas of the tools named in `allowed` (all when `None`).
    pub fn offered(&self, allowed: Option<&[String]>) -> Vec<ToolSchema> {
        self.schemas
            .iter()
            .filter(|s| allowed.is_none_or(|a| a.contains(&s.function.name)))
            .cloned()
            .collect()
    }

    /// Whether `name` is one of the server's tools as configured.
    pub fn has(&self, name: &str) -> bool {
        self.schemas.iter().any(|s| s.function.name == name)
    }

    /// The advisor's settings.
    pub fn advisor(&self) -> &AdvisorSettings {
        &self.settings.advisor
    }

    /// Most characters of one result given to the model.
    pub fn result_chars(&self) -> usize {
        self.settings.result_chars
    }

    /// Title overlap above which two documents are one paper.
    pub fn same_title(&self) -> f64 {
        self.settings.same_title
    }

    /// Papers after which the model is told to run the analysis; 0 never.
    pub fn gap_papers(&self) -> usize {
        self.settings.gap_papers
    }

    /// Most calls in one answer; `usize::MAX` when the setting is 0 (no limit).
    pub fn max_calls(&self) -> usize {
        match self.settings.max_calls {
            0 => usize::MAX,
            n => n,
        }
    }

    /// The folder `code_execution` keeps for the answer `answer`.
    pub fn workspace(&self, answer: &str) -> PathBuf {
        let safe: String = answer
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.root.join(format!("code-{safe}"))
    }

    /// Runs `name` with the JSON `arguments`; `answer` names the answer (the folder of `code_execution`).
    pub async fn call(&self, name: &str, arguments: &str, answer: &str) -> Outcome {
        let mut args: Map<String, Value> = serde_json::from_str(arguments).unwrap_or_default();
        if name == WEB_FETCH {
            // the whole document for the analysis; the model gets the cut below
            args.insert("max_chars".into(), json!(DOCUMENT_CHARS));
        }
        let input = args
            .get("query")
            .or_else(|| args.get("url"))
            .or_else(|| args.get("language"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if name.starts_with(BROWSER_PREFIX) && self.has(name) {
            let value = self.browse(name, args, answer).await;
            return self.outcome(name, &input, &value);
        }
        let renderer = self.renderer.clone();
        let (web, search_web, settings, root) = (
            Arc::clone(&self.web),
            self.search_web.clone(),
            self.settings.clone(),
            self.root.clone(),
        );
        let owned = name.to_owned();
        let code = (name == CODE_EXECUTION).then(|| (self.sandbox.clone(), self.workspace(answer)));
        let ran = tokio::task::spawn_blocking(move || match code {
            Some((sandbox, folder)) => run_code(&settings, sandbox, &folder, &args),
            None => {
                let mut ctx = Self::context(&settings, &root)?.with_web(web);
                if let Some(search) = search_web {
                    ctx = ctx.with_search_web(search);
                }
                if let Some(renderer) = renderer {
                    ctx = ctx.with_renderer(renderer);
                }
                if let Some(key) = &settings.paper_key {
                    ctx = ctx.with_paper_key(key.0.clone());
                }
                Ok::<Value, String>(Registry::server_web(ctx).call(&owned, &args))
            }
        })
        .await;
        let value = match ran {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => json!({"error": {"code": "server_tool_failed", "message": e}}),
            Err(e) => json!({"error": {"code": "server_tool_failed", "message": e.to_string()}}),
        };
        self.outcome(name, &input, &value)
    }

    /// Runs a `browser_*` member in the session of `answer`, opening it on the first call.
    async fn browse(&self, name: &str, args: Map<String, Value>, answer: &str) -> Value {
        let (browsers, web, settings) = (
            Arc::clone(&self.browsers),
            Arc::clone(&self.web),
            self.settings.clone(),
        );
        let (name, answer) = (name.to_owned(), answer.to_owned());
        let ran = tokio::task::spawn_blocking(move || {
            let existing = lock(&browsers).get(&answer).cloned();
            let session = match existing {
                Some(s) => s,
                None => {
                    if lock(&browsers).len() >= settings.browser.max_sessions.max(1) {
                        return json!({"error": {"code": "browser_busy",
                            "message": "every browser on the server is in use; try again later or answer without it"}});
                    }
                    let timeout = Duration::from_secs(settings.web.timeout_seconds.max(1) * 3);
                    match ServerBrowser::open(
                        &settings.web.render_url,
                        timeout,
                        web,
                        settings.web.blocked_domains.clone(),
                    ) {
                        Ok(b) => {
                            let b = Arc::new(Mutex::new(b));
                            lock(&browsers).insert(answer.clone(), Arc::clone(&b));
                            b
                        }
                        Err(e) => {
                            return json!({"error": {"code": e.code, "message": e.message}});
                        }
                    }
                }
            };
            let mut browser = lock(&session);
            browser.call(&name, &args)
        })
        .await;
        ran.unwrap_or_else(
            |e| json!({"error": {"code": "server_tool_failed", "message": e.to_string()}}),
        )
    }

    /// Removes the folder and closes the browser of the answer `answer`, when it has them.
    pub fn forget(&self, answer: &str) {
        lock(&self.browsers).remove(answer);
        let folder = self.workspace(answer);
        if folder.exists() {
            std::fs::remove_dir_all(folder).ok();
        }
    }

    fn outcome(&self, name: &str, input: &str, value: &Value) -> Outcome {
        let error = value
            .get("error")
            .map(|e| {
                e.get("message")
                    .and_then(Value::as_str)
                    .map_or_else(|| e.to_string(), str::to_owned)
            })
            .unwrap_or_default();
        let mut sources = Vec::new();
        let mut push = |v: &Value| {
            let url = ["pdf_url", "url"]
                .iter()
                .find_map(|k| v.get(*k).and_then(Value::as_str).filter(|u| !u.is_empty()));
            if let Some(url) = url {
                sources.push(json!({
                    "title": v.get("title").and_then(Value::as_str).unwrap_or(url),
                    "url": url,
                    "year": v.get("year").cloned().unwrap_or(Value::Null),
                }));
            }
        };
        match value.get("results").and_then(Value::as_array) {
            Some(list) => list.iter().for_each(&mut push),
            None if error.is_empty() => push(value),
            None => {}
        }
        let document = (name == WEB_FETCH && error.is_empty())
            .then(|| {
                let text = value.get("content").and_then(Value::as_str)?;
                let field = |k: &str| value.get(k).and_then(Value::as_str).unwrap_or_default();
                Some(Document {
                    origin: value
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or(input)
                        .to_owned(),
                    title: field("title").to_owned(),
                    text: text.to_owned(),
                    read_by: if field("read_by").is_empty() {
                        "html".to_owned()
                    } else {
                        field("read_by").to_owned()
                    },
                })
            })
            .flatten();
        let browser = name.starts_with(BROWSER_PREFIX);
        // a page is text: given as it is, not escaped into JSON
        let full = match value.get("content").and_then(Value::as_str) {
            Some(page) if browser && error.is_empty() => page.to_owned(),
            _ => value.to_string(),
        };
        let limit = if browser {
            self.settings.browser.result_chars
        } else {
            self.settings.result_chars
        };
        let text = cut(&full, limit);
        Outcome {
            text,
            record: json!({
                "name": name,
                "input": input,
                "ok": error.is_empty(),
                "error": error,
                "sources": sources,
            }),
            document,
        }
    }
}

/// One `code_execution` run: the program is written into the answer's folder and run there by the client's own
/// `bash` tool, confined by the sandbox (no network, writes in that folder alone), within the time and output limits.
fn run_code(
    settings: &ServerToolSettings,
    sandbox: Option<Arc<Sandbox>>,
    folder: &std::path::Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let Some(sandbox) = sandbox else {
        return Ok(json!({"error": {"code": "sandbox_unavailable",
            "message": "this server has no sandbox, so no code is run"}}));
    };
    let code = args.get("code").and_then(Value::as_str).unwrap_or_default();
    if code.trim().is_empty() {
        return Ok(json!({"error": {"code": "invalid_arguments", "message": "`code` is empty"}}));
    }
    let language = args
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("python");
    std::fs::create_dir_all(folder).map_err(|e| format!("cannot make the code folder: {e}"))?;
    let command = match language {
        "python" => {
            std::fs::write(folder.join("main.py"), code)
                .map_err(|e| format!("cannot write the program: {e}"))?;
            format!("{} main.py", settings.code.python)
        }
        "bash" => code.to_owned(),
        other => {
            return Ok(json!({"error": {"code": "invalid_arguments",
                "message": format!("language `{other}`: python or bash")}}));
        }
    };
    let ctx = ServerTools::context(settings, folder)?.with_sandbox(sandbox);
    let mut registry = Registry::client(ctx);
    let mut out = registry.call(
        laris_tools::names::BASH,
        &json!({"command": command})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    if let Some(map) = out.as_object_mut() {
        map.remove("cwd");
        map.insert("language".into(), json!(language));
    }
    Ok(out)
}

/// A transport for the schemas only.
struct Refuse;

impl WebTransport for Refuse {
    fn get(&self, _url: &str, _accept: &str) -> Result<Page, ToolError> {
        Err(ToolError::new("web_unavailable", "not a call"))
    }
}

/// `text` cut to `limit` characters, with a note when cut.
pub fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{kept}\n[cut at {limit} characters]")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> ServerTools {
        ServerTools::new(ServerToolSettings {
            enabled: true,
            ..ServerToolSettings::default()
        })
        .unwrap()
        .unwrap()
    }

    #[test]
    fn zero_calls_and_zero_papers_mean_no_limit() {
        let open = ServerTools::new(ServerToolSettings {
            enabled: true,
            max_calls: 0,
            gap_papers: 0,
            ..ServerToolSettings::default()
        })
        .unwrap()
        .unwrap();
        assert_eq!(open.max_calls(), usize::MAX);
        assert_eq!(open.gap_papers(), 0);
        assert_eq!(tools().max_calls(), 12);
    }

    #[test]
    fn off_by_default_and_only_server_tools() {
        assert!(
            ServerTools::new(ServerToolSettings::default())
                .unwrap()
                .is_none()
        );
        let t = tools();
        let names: Vec<_> = t
            .offered(None)
            .into_iter()
            .map(|s| s.function.name)
            .collect();
        assert!(names.iter().all(|n| SERVER_TOOLS.contains(&n.as_str())));
        assert!(names.contains(&"paper_search".to_owned()));
        assert!(
            !names.iter().any(|n| n == CODE_EXECUTION || n == ADVISOR),
            "code execution and the advisor are off by default: {names:?}"
        );
        assert!(
            !names
                .iter()
                .any(|n| n == "bash" || n == "str_replace_based_edit_tool" || n == "memory")
        );
    }

    #[test]
    fn the_workflow_chooses_among_the_server_tools() {
        let t = ServerTools::new(ServerToolSettings {
            enabled: true,
            advisor: AdvisorSettings {
                enabled: true,
                ..AdvisorSettings::default()
            },
            ..ServerToolSettings::default()
        })
        .unwrap()
        .unwrap();
        let allowed = vec!["paper_search".to_owned(), ADVISOR.to_owned()];
        let names: Vec<_> = t
            .offered(Some(&allowed))
            .into_iter()
            .map(|s| s.function.name)
            .collect();
        assert_eq!(names, vec!["paper_search".to_owned(), ADVISOR.to_owned()]);
        assert!(t.has(ADVISOR) && !t.has(CODE_EXECUTION));
    }

    /// The sandbox helper, built on demand (a dependency's binary is not built by `cargo test`).
    fn helper() -> Option<PathBuf> {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let built = std::process::Command::new(cargo)
            .args([
                "build",
                "--offline",
                "-p",
                "laris-sandbox",
                "--bin",
                "laris-sandbox-helper",
            ])
            .status()
            .is_ok_and(|s| s.success());
        let exe = std::env::current_exe().ok()?;
        built
            .then(|| {
                exe.ancestors()
                    .map(|dir| dir.join("laris-sandbox-helper"))
                    .find(|path| path.is_file())
            })
            .flatten()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn code_runs_confined_in_a_folder_of_its_answer() {
        let Ok(Some(t)) = ServerTools::new(ServerToolSettings {
            enabled: true,
            code: CodeSettings {
                enabled: true,
                sandbox_helper: helper(),
                ..CodeSettings::default()
            },
            ..ServerToolSettings::default()
        }) else {
            panic!("server tools");
        };
        if !t.has(CODE_EXECUTION) {
            eprintln!(
                "no sandbox on this machine: code_execution is not offered, as it must not be"
            );
            return;
        }
        let o = t
            .call(
                CODE_EXECUTION,
                r#"{"language": "bash", "code": "echo 6 > n.txt; cat n.txt"}"#,
                "a1",
            )
            .await;
        assert!(o.record["ok"] == true, "{}", o.text);
        assert!(o.text.contains("6"), "{}", o.text);
        // the next call of the answer sees the file; the network is closed
        let o = t
            .call(
                CODE_EXECUTION,
                r#"{"language": "bash", "code": "cat n.txt; (exec 3<>/dev/tcp/1.1.1.1/80) 2>/dev/null && echo open || echo closed"}"#,
                "a1",
            )
            .await;
        assert!(
            o.text.contains("6") && o.text.contains("closed"),
            "{}",
            o.text
        );
        t.forget("a1");
        assert!(!t.workspace("a1").exists());
        let o = t
            .call(CODE_EXECUTION, r#"{"language": "ruby", "code": "x"}"#, "a2")
            .await;
        assert_eq!(o.record["ok"], false);
    }

    #[test]
    fn a_result_names_its_sources() {
        let t = tools();
        let found = json!({"query": "q", "results": [
            {"title": "A", "url": "https://a.org/x", "pdf_url": "https://a.org/x.pdf", "year": 2024},
            {"title": "B", "url": "https://b.org/y", "pdf_url": ""}]});
        let o = t.outcome("paper_search", "q", &found);
        assert_eq!(o.record["sources"][0]["url"], "https://a.org/x.pdf");
        assert_eq!(o.record["sources"][1]["url"], "https://b.org/y");
        let read = json!({"url": "https://a.org/x.pdf", "title": "A", "content": "text"});
        let o = t.outcome("web_fetch", "https://a.org/x.pdf", &read);
        assert_eq!(o.document.unwrap().text, "text");
        let failed = json!({"error": {"code": "blocked", "message": "not public"}});
        let o = t.outcome("web_fetch", "http://10.0.0.1/", &failed);
        assert_eq!(o.record["ok"], false);
        assert_eq!(o.record["error"], "not public");
        assert!(cut(&"x".repeat(50), 10).starts_with("xxxxxxxxxx\n[cut"));
    }

    #[test]
    fn a_topic_needs_three_facets_and_a_paper_needs_text() {
        let settings = laris_gap::Settings::from_toml(
            &std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.laris/gap.toml"),
            )
            .unwrap(),
        )
        .unwrap();
        let ok = json!({"question": "q?", "concepts": {
            "method": {"Probe": ["probe", "probing"]}, "setting": {"QA": ["qa"]}, "issue": {"Cost": ["cost"]}}});
        let topic = topic_from(&ok, &settings).unwrap();
        assert_eq!(topic.concepts["method"]["Probe"], ["probe", "probing"]);
        assert!(!topic.conflict.negative.is_empty(), "the policy's cues");
        let missing = json!({"question": "q?", "concepts": {"method": {"Probe": ["probe"]}}});
        assert!(
            topic_from(&missing, &settings)
                .unwrap_err()
                .contains("setting")
        );
        let mut lib = Library::default();
        lib.note_years(
            &json!({"sources": [{"url": "https://a.org/x.pdf", "year": 2024,
            "title": "RAGTruth: A Hallucination Corpus for Retrieval-Augmented Models"}]}),
        );
        let doc = |origin: &str, words: usize| Document {
            origin: origin.into(),
            title: "RAGTruth: A Hallucination Corpus for Retrieval-Augmented Models".into(),
            text: "word ".repeat(words),
            read_by: "text_layer".into(),
        };
        assert_eq!(
            lib.add(doc("https://a.org/x.pdf", 300), 0.9).as_deref(),
            Some("P1")
        );
        assert_eq!(lib.papers[0].year, Some(2024));
        assert!(lib.papers[0].title.starts_with("RAGTruth"));
        assert!(
            lib.add(doc("https://a.org/x.pdf", 300), 0.9).is_none(),
            "once"
        );
        assert!(
            lib.add(doc("https://b.org/", 20), 0.9).is_none(),
            "too short"
        );
        let mut copy = doc("https://c.org/abs", 300);
        copy.title = "RAGTruth: a hallucination corpus for retrieval-augmented models".into();
        assert!(
            lib.add(copy, 0.9).is_none(),
            "the same title from another address"
        );
        assert_eq!(lib.unextracted().len(), 1);
    }

    #[test]
    fn an_attached_arxiv_paper_is_not_read_again_and_the_unread_are_listed() {
        assert_eq!(arxiv_id("2401.00396v2.pdf").as_deref(), Some("2401.00396"));
        assert_eq!(
            arxiv_id("https://papers.example.org/pdf/2502.17125").as_deref(),
            Some("2502.17125")
        );
        assert_eq!(arxiv_id("https://a.org/12345.678"), None);
        let mut lib = Library::default();
        let attached = Document {
            origin: "2401.00396v2.pdf".into(),
            title: String::new(),
            text: "word ".repeat(300),
            read_by: "attachment".into(),
        };
        assert_eq!(lib.add(attached, 0.9).as_deref(), Some("P1"));
        let records = vec![
            json!({"name": "paper_search", "sources": [
                {"title": "RAGTruth", "url": "https://papers.example.org/pdf/2401.00396"},
                {"title": "LettuceDetect", "url": "https://papers.example.org/pdf/2502.17125"},
                {"title": "ReDeEP", "url": "https://papers.example.org/pdf/2410.11414"}]}),
            json!({"name": "paper_search", "sources": [
                {"title": "LettuceDetect", "url": "https://papers.example.org/pdf/2502.17125v2"}]}),
            json!({"name": "web_fetch", "input": "https://papers.example.org/pdf/2410.11414", "sources": []}),
            json!({"name": "web_search", "sources": [{"title": "A blog", "url": "https://blog.example/x"}]}),
        ];
        assert_eq!(
            lib.unread(&records, 0.9),
            vec!["https://papers.example.org/pdf/2502.17125".to_owned()],
            "the attachment, the fetched one, a second copy and web pages are left out"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_private_address_is_refused() {
        let t = tools();
        let o = t
            .call("web_fetch", r#"{"url": "http://127.0.0.1:1/"}"#, "a")
            .await;
        assert_eq!(o.record["ok"], false, "{:?}", o.record);
    }
}
