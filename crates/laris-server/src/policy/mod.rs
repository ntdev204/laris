//! The policy gateway of the server (SR-S4): the system prompt, rules, workflows and help text come from `.laris/`
//! and are composed on the server only; the integrity lock is checked before the server listens; what the model
//! says is guarded on its way out; the model's reasoning is kept for the operator and never sent to a client.
//!
//! * [`integrity`]: the lock, `.laris/integrity.toml`.
//! * [`compose`]: the system prompt.
//! * [`workflows`]: narrowing procedures.
//! * [`guard`]: secrets, leaks, the canary.
//! * [`reasoning`]: where the reasoning goes.
//! * [`gateway`]: the [`PolicyGateway`] backend that puts them around the model.

pub mod compose;
pub mod gateway;
pub mod guard;
pub mod integrity;
pub mod reasoning;
pub mod reasoning_pg;
pub mod render;
mod routes;
pub mod server_tools;
pub mod skills;
pub mod workflows;

pub use compose::{Composed, Composer, PromptError, PromptSettings};
pub use gateway::{PLAN_TOOL, Policy, PolicyGateway};
pub use guard::{GuardSettings, LeakDetector, SecretRedactor, StreamGuard};
pub use integrity::{IntegrityError, Snapshot};
pub use reasoning::{
    DiscardReasoning, MemoryReasoning, ReasoningRecord, ReasoningSink, ReasoningStore,
    ThinkSplitter,
};
pub use reasoning_pg::PgReasoning;
pub use routes::{help, reasoning as reasoning_route, workflows as workflows_route};
pub use skills::{LoadError, SKILL_TOOL, Skill, SkillSettings, Skills};
pub use workflows::{Workflow, WorkflowError, Workflows};

use crate::brain::{Brain, BrainSettings};
use guard::Guard;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// A policy that cannot be loaded. The message names a file or a setting, never content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PolicyError {
    /// A required variable is not set.
    #[error("{0} is required")]
    Missing(&'static str),
    /// A variable has a value of the wrong form.
    #[error("{name} is invalid: {reason}")]
    Invalid {
        /// Variable name.
        name: &'static str,
        /// What is wrong.
        reason: &'static str,
    },
    /// The protected files are unreadable or differ from the lock.
    #[error(transparent)]
    Integrity(#[from] IntegrityError),
    /// The prompt cannot be composed.
    #[error(transparent)]
    Prompt(#[from] PromptError),
    /// A workflow file does not load.
    #[error(transparent)]
    Workflow(#[from] WorkflowError),
    /// The guard cannot be built.
    #[error("guard: {0}")]
    Guard(String),
    /// `prefilter.toml`, `harness.toml` or `gap.toml` does not load.
    #[error("{0}")]
    Pipeline(String),
    /// No source of randomness.
    #[error("no source of randomness")]
    Random,
}

/// Settings of the policy gateway, from `LARIS_SERVER__*` variables.
#[derive(Debug, Clone)]
pub struct PolicyConfig {
    /// The project root that holds `LARIS.md` and `.laris/` (`LARIS_SERVER__POLICY_ROOT`, required).
    pub root: PathBuf,
    /// Prompt names and limits.
    pub prompt: PromptSettings,
    /// Guard settings.
    pub guard: GuardSettings,
    /// Tags that wrap inline reasoning (`LARIS_SERVER__THINK_TAGS`, JSON list of `[open, close]`).
    pub think_tags: Vec<(String, String)>,
    /// System skills.
    pub skills: SkillSettings,
    /// The system brain.
    pub brain: BrainSettings,
    /// The tools the server runs for a client that has none (T273).
    pub server_tools: server_tools::ServerToolSettings,
}

impl PolicyConfig {
    /// A configuration with the defaults.
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            prompt: PromptSettings::default(),
            guard: GuardSettings::default(),
            think_tags: vec![("<think>".to_owned(), "</think>".to_owned())],
            skills: SkillSettings::default(),
            brain: BrainSettings::default(),
            server_tools: server_tools::ServerToolSettings::default(),
        }
    }

    /// Reads the settings from `env` (variable name to value).
    pub fn from_env(env: &HashMap<String, String>) -> Result<Self, PolicyError> {
        let get = |name: &'static str| env.get(name).map(|v| v.trim()).filter(|v| !v.is_empty());
        let root_name = "LARIS_SERVER__POLICY_ROOT";
        let mut cfg = Self::with_root(get(root_name).ok_or(PolicyError::Missing(root_name))?);
        let number = |name: &'static str, min: usize| -> Result<Option<usize>, PolicyError> {
            match get(name) {
                None => Ok(None),
                Some(v) => match v.parse::<usize>() {
                    Ok(n) if n >= min => Ok(Some(n)),
                    _ => Err(PolicyError::Invalid {
                        name,
                        reason: "expected a whole number in range",
                    }),
                },
            }
        };
        let flag = |name: &'static str| -> Result<Option<bool>, PolicyError> {
            match get(name) {
                None => Ok(None),
                Some("true" | "1") => Ok(Some(true)),
                Some("false" | "0") => Ok(Some(false)),
                Some(_) => Err(PolicyError::Invalid {
                    name,
                    reason: "expected true or false",
                }),
            }
        };
        if let Some(v) = get("LARIS_SERVER__ASSISTANT_NAME") {
            cfg.prompt.assistant_name = v.to_owned();
        }
        if let Some(v) = get("LARIS_SERVER__REPLY_LANGUAGE") {
            cfg.prompt.reply_language = v.to_owned();
        }
        let p = &mut cfg.prompt;
        for (name, slot, min) in [
            (
                "LARIS_SERVER__MAX_INSTRUCTION_CHARS",
                &mut p.max_instruction_chars,
                1,
            ),
            ("LARIS_SERVER__MAX_MEMORY_CHARS", &mut p.max_memory_chars, 0),
            (
                "LARIS_SERVER__SKILLS_INDEX_CHARS",
                &mut p.skills_index_chars,
                0,
            ),
            (
                "LARIS_SERVER__USER_PREFERENCES_MAX_CHARS",
                &mut p.user_preferences_max_chars,
                0,
            ),
            (
                "LARIS_SERVER__WORKFLOW_MAX_CHARS",
                &mut p.workflow_max_chars,
                1,
            ),
        ] {
            if let Some(n) = number(name, min)? {
                *slot = n;
            }
        }
        let g = &mut cfg.guard;
        for (name, slot, min) in [
            (
                "LARIS_SERVER__LEAK_SHINGLE_WORDS",
                &mut g.leak_shingle_words,
                1,
            ),
            (
                "LARIS_SERVER__LEAK_MIN_SHINGLES",
                &mut g.leak_min_shingles,
                1,
            ),
            (
                "LARIS_SERVER__LEAK_MAX_SHINGLES",
                &mut g.leak_max_shingles,
                1,
            ),
            (
                "LARIS_SERVER__STREAM_HOLDBACK_CHARS",
                &mut g.stream_holdback_chars,
                0,
            ),
        ] {
            if let Some(n) = number(name, min)? {
                *slot = n;
            }
        }
        if let Some(b) = flag("LARIS_SERVER__LEAK_DETECTION")? {
            g.leak_detection = b;
        }
        if let Some(b) = flag("LARIS_SERVER__CANARY")? {
            g.canary_enabled = b;
        }
        if let Some(list) = get("LARIS_SERVER__EXTRA_SECRET_ENV") {
            g.extra_secret_env = list
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(b) = flag("LARIS_SERVER__SKILLS")? {
            cfg.skills.enabled = b;
        }
        if let Some(n) = number("LARIS_SERVER__SKILL_MAX_CHARS", 1)? {
            cfg.skills.max_chars = n;
        }
        if let Some(n) = number("LARIS_SERVER__SKILL_MAX_LOADS", 0)? {
            cfg.skills.max_loads = n;
        }
        if let Some(b) = flag("LARIS_SERVER__BRAIN")? {
            cfg.brain.enabled = b;
        }
        if let Some(v) = get("LARIS_SERVER__BRAIN_ROOT_NOTE") {
            cfg.brain.root_note = v.to_owned();
        }
        let b = &mut cfg.brain;
        for (name, slot, min) in [
            ("LARIS_SERVER__BRAIN_MAX_DEPTH", &mut b.max_depth, 1),
            (
                "LARIS_SERVER__BRAIN_SUMMARY_CHARS",
                &mut b.summary_chars,
                20,
            ),
            ("LARIS_SERVER__BRAIN_INDEX_CHARS", &mut b.index_chars, 100),
            ("LARIS_SERVER__BRAIN_OPEN_CHARS", &mut b.open_chars, 100),
            ("LARIS_SERVER__BRAIN_TURN_CHARS", &mut b.turn_chars, 100),
            ("LARIS_SERVER__BRAIN_BRIEF_CHARS", &mut b.brief_chars, 100),
            ("LARIS_SERVER__BRAIN_MAX_CALLS", &mut b.max_calls, 0),
        ] {
            if let Some(n) = number(name, min)? {
                *slot = n;
            }
        }
        if let Some(b) = flag("LARIS_SERVER__SERVER_TOOLS")? {
            cfg.server_tools.enabled = b;
        }
        if let Some(n) = number("LARIS_SERVER__SERVER_TOOLS_MAX_CALLS", 0)? {
            cfg.server_tools.max_calls = n;
        }
        if let Some(v) = get("LARIS_SERVER__SERVER_TOOLS_SAME_TITLE") {
            cfg.server_tools.same_title = v
                .parse::<f64>()
                .ok()
                .filter(|x| (0.0..=1.0).contains(x))
                .ok_or(PolicyError::Invalid {
                    name: "LARIS_SERVER__SERVER_TOOLS_SAME_TITLE",
                    reason: "expected a number from 0 to 1",
                })?;
        }
        if let Some(n) = number("LARIS_SERVER__SERVER_TOOLS_GAP_PAPERS", 0)? {
            cfg.server_tools.gap_papers = n;
        }
        if let Some(n) = number("LARIS_SERVER__SERVER_TOOLS_RESULT_CHARS", 200)? {
            cfg.server_tools.result_chars = n;
        }
        let web = &mut cfg.server_tools.web;
        for (name, slot) in [
            ("LARIS_SERVER__WEB_SEARCH_URL", &mut web.search_url),
            (
                "LARIS_SERVER__WEB_FALLBACK_SEARCH_URL",
                &mut web.fallback_search_url,
            ),
            (
                "LARIS_SERVER__WEB_PAPER_SEARCH_URL",
                &mut web.paper_search_url,
            ),
            ("LARIS_SERVER__WEB_USER_AGENT", &mut web.user_agent),
        ] {
            if let Some(v) = get(name) {
                v.clone_into(slot);
            }
        }
        for (name, slot) in [
            ("LARIS_SERVER__WEB_CONTACT", &mut web.contact),
            ("LARIS_SERVER__WEB_ROBOTS_AGENT", &mut web.robots_agent),
        ] {
            if let Some(v) = get(name) {
                v.clone_into(slot);
            }
        }
        if let Some(v) = get("LARIS_SERVER__WEB_SEMANTIC_SCHOLAR_URL") {
            v.clone_into(&mut web.semantic_scholar_url);
        }
        if let Some(v) = get("LARIS_SERVER__WEB_RENDER_URL") {
            v.clone_into(&mut web.render_url);
        }
        if let Some(n) = number("LARIS_SERVER__WEB_RENDER_MIN_CHARS", 0)? {
            web.render_min_chars = u32::try_from(n).unwrap_or(u32::MAX);
        }
        if let Some(v) = get("LARIS_SERVER__WEB_PAPER_SOURCE") {
            use laris_config::settings::PaperSource;
            web.paper_source = match v.trim() {
                "auto" => PaperSource::Auto,
                "semantic_scholar" => PaperSource::SemanticScholar,
                "openalex" => PaperSource::Openalex,
                _ => {
                    return Err(PolicyError::Invalid {
                        name: "LARIS_SERVER__WEB_PAPER_SOURCE",
                        reason: "expected auto, semantic_scholar or openalex",
                    });
                }
            };
        }
        // Semantic Scholar's key: a Docker secret file, or the value itself; an empty file means no key
        if let Some(path) =
            get("LARIS_SERVER__SEMANTIC_SCHOLAR_KEY_FILE").filter(|p| !p.trim().is_empty())
        {
            let key = std::fs::read_to_string(path.trim()).map_err(|_| PolicyError::Invalid {
                name: "LARIS_SERVER__SEMANTIC_SCHOLAR_KEY_FILE",
                reason: "the file cannot be read",
            })?;
            cfg.server_tools.paper_key =
                Some(server_tools::Secret(key.trim().to_owned())).filter(|k| !k.0.is_empty());
        } else if let Some(key) =
            get("LARIS_SERVER__SEMANTIC_SCHOLAR_KEY").filter(|k| !k.trim().is_empty())
        {
            cfg.server_tools.paper_key = Some(server_tools::Secret(key.trim().to_owned()));
        }
        let web = &mut cfg.server_tools.web;
        if let Some(b) = flag("LARIS_SERVER__WEB_RESPECT_ROBOTS")? {
            web.respect_robots = b;
        }
        if let Some(n) = number("LARIS_SERVER__WEB_HOST_INTERVAL_MS", 0)? {
            web.host_interval_ms = n as u64;
        }
        if let Some(n) = number("LARIS_SERVER__WEB_CACHE_SECONDS", 0)? {
            web.cache_seconds = n as u64;
        }
        if let Some(n) = number("LARIS_SERVER__WEB_CACHE_ENTRIES", 1)? {
            web.cache_entries = u32::try_from(n).unwrap_or(u32::MAX);
        }
        if let Some(list) = get("LARIS_SERVER__WEB_BLOCKED_DOMAINS") {
            web.blocked_domains = list
                .split(',')
                .map(|d| d.trim().to_owned())
                .filter(|d| !d.is_empty())
                .collect();
        }
        if let Some(n) = number("LARIS_SERVER__WEB_TIMEOUT_SECONDS", 1)? {
            web.timeout_seconds = n as u64;
        }
        if let Some(n) = number("LARIS_SERVER__WEB_MAX_BYTES", 1024)? {
            web.max_bytes = n as u64;
        }
        let code = &mut cfg.server_tools.code;
        if let Some(b) = flag("LARIS_SERVER__CODE_EXECUTION")? {
            code.enabled = b;
        }
        if let Some(n) = number("LARIS_SERVER__CODE_EXECUTION_TIMEOUT_SECONDS", 1)? {
            code.timeout_seconds = n as f64;
        }
        if let Some(n) = number("LARIS_SERVER__CODE_EXECUTION_OUTPUT_CHARS", 100)? {
            code.output_chars = u32::try_from(n).unwrap_or(u32::MAX);
        }
        if let Some(v) = get("LARIS_SERVER__CODE_EXECUTION_PYTHON") {
            v.clone_into(&mut code.python);
        }
        if let Some(v) = get("LARIS_SANDBOX_HELPER") {
            code.sandbox_helper = Some(PathBuf::from(v));
        }
        if let Some(b) = flag("LARIS_SERVER__BROWSER")? {
            cfg.server_tools.browser.enabled = b;
        }
        if let Some(n) = number("LARIS_SERVER__BROWSER_SESSIONS", 1)? {
            cfg.server_tools.browser.max_sessions = n;
        }
        if let Some(n) = number("LARIS_SERVER__BROWSER_RESULT_CHARS", 1_000)? {
            cfg.server_tools.browser.result_chars = n;
        }
        let advisor = &mut cfg.server_tools.advisor;
        if let Some(b) = flag("LARIS_SERVER__ADVISOR")? {
            advisor.enabled = b;
        }
        if let Some(b) = flag("LARIS_SERVER__ADVISOR_THINKING")? {
            advisor.thinking = b;
        }
        for (name, slot, min) in [
            ("LARIS_SERVER__ADVISOR_MAX_CALLS", &mut advisor.max_calls, 0),
            (
                "LARIS_SERVER__ADVISOR_MAX_TOKENS",
                &mut advisor.max_tokens,
                256,
            ),
            (
                "LARIS_SERVER__ADVISOR_TRANSCRIPT_CHARS",
                &mut advisor.transcript_chars,
                1_000,
            ),
        ] {
            if let Some(n) = number(name, min)? {
                *slot = n;
            }
        }
        if let Some(text) = get("LARIS_SERVER__THINK_TAGS") {
            cfg.think_tags = serde_json::from_str::<Vec<(String, String)>>(text).map_err(|_| {
                PolicyError::Invalid {
                    name: "LARIS_SERVER__THINK_TAGS",
                    reason: "expected a JSON list of [open, close] pairs",
                }
            })?;
        }
        Ok(cfg)
    }
}

impl Policy {
    /// Checks the policy against its lock and builds it. `environ` is the process environment, read for the
    /// secrets the guard must hide; `home` is the user's home folder, hidden in paths.
    ///
    /// A policy that does not match `integrity.lock` is an error: the server does not start.
    pub fn load(
        config: &PolicyConfig,
        environ: impl IntoIterator<Item = (String, String)>,
        home: Option<&str>,
    ) -> Result<Self, PolicyError> {
        let snapshot = integrity::verified(&config.root)?;
        let composer = Composer::new(&snapshot, config.prompt.clone())?;
        let workflows = Workflows::load(&snapshot)?;
        let help = snapshot
            .text(integrity::HELP_FILE)
            .and_then(Result::ok)
            .map(|t| t.trim().to_owned())
            .unwrap_or_default();
        // every confidential text, composed once as a session would see it
        let boot = composer.compose(&compose::Inputs {
            session_id: "boot",
            date: &gateway::today(),
            ..compose::Inputs::default()
        });
        let brain = Brain::load(&config.root, config.brain.clone());
        let brain_texts = brain.texts();
        let leak = LeakDetector::new(
            &config.guard,
            boot.confidential
                .iter()
                .chain(&brain_texts)
                .map(String::as_str),
        );
        let root_text = config.root.to_string_lossy();
        let redactor = SecretRedactor::new(&config.guard, environ, Some(&root_text), home)
            .map_err(|e| PolicyError::Guard(e.to_string()))?;
        let secret: [u8; 32] = crate::access::random_bytes(32)
            .ok()
            .and_then(|b| b.try_into().ok())
            .ok_or(PolicyError::Random)?;
        let skills = Skills::load(&config.root, config.skills.clone());
        let prefilter = match snapshot.text(integrity::PREFILTER_FILE) {
            Some(text) => {
                let variables = HashMap::from([
                    ("help".to_owned(), help.clone()),
                    ("version".to_owned(), composer.version().to_owned()),
                ]);
                let rules = laris_policy::Prefilter::from_toml(text?, &variables)
                    .map_err(|e| PolicyError::Pipeline(e.to_string()))?;
                Some(Arc::new(rules))
            }
            None => None,
        };
        let harness = match snapshot.text(integrity::HARNESS_FILE) {
            Some(text) => Some(
                laris_policy::HarnessConfig::from_toml(text?)
                    .map_err(|e| PolicyError::Pipeline(e.to_string()))?,
            ),
            None => None,
        };
        let gap = match snapshot.text(integrity::GAP_FILE) {
            Some(text) => Some(Arc::new(
                laris_gap::Settings::from_toml(text?).map_err(PolicyError::Pipeline)?,
            )),
            None => None,
        };
        let server_tools = server_tools::ServerTools::new(config.server_tools.clone())
            .map_err(PolicyError::Pipeline)?
            .map(Arc::new);
        // the advisor's own instructions (T298); without them the advisor is not offered
        let advisor = match snapshot.text(integrity::ADVISOR_FILE) {
            Some(text) => Some(text?.trim().to_owned()).filter(|t| !t.is_empty()),
            None => None,
        };
        Ok(Self {
            server_tools,
            advisor,
            composer,
            workflows,
            skills,
            brain,
            help,
            guard: Guard::new(Arc::new(redactor), leak, config.guard.stream_holdback_chars),
            canary_enabled: config.guard.canary_enabled,
            think_tags: config.think_tags.clone(),
            secret,
            prefilter,
            harness,
            gap,
        })
    }
}
