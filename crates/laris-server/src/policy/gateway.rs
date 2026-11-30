//! The policy gateway (SR-S4): a [`Backend`] that stands between the HTTP layer and the model.
//!
//! The client sends what belongs to the user: the conversation, its tool schemas and its own layers. The gateway
//! adds what belongs to the system — the system prompt composed from `.laris/`, the workflow — narrows the tools to
//! the workflow's list, calls the model behind it, and filters what comes back: reasoning goes to the operator's
//! [`ReasoningSink`] and never to the client, credentials and internal text are hidden or stopped, and tool calls
//! that repeat internal text are dropped. Nothing of `.laris/` is sent back. The gateway keeps no per-user state.

use super::compose::{Composer, Inputs};
use super::guard::{Guard, StreamGuard};
use super::reasoning::{ReasoningRecord, ReasoningSink, TagPair, ThinkSplitter};
use super::server_tools::{self, GAP_TOOL};
use super::skills::SKILL_TOOL;
use super::workflows::Workflows;
use crate::backend::{Backend, ChunkStream, StreamFailure};
use crate::brain::{BRAIN_TOOL, Consulted};
use crate::error::ApiError;
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use hmac::{Hmac, Mac};
use laris_protocol::chat::{
    ChatMessage, Content, FinishReason, FunctionKind, Role, ToolCall, ToolCallFunction, Usage,
};
use laris_protocol::p1::{
    ChatRequest, ChatResponseChunk, EmbedRequest, EmbedResponse, Kind, LarisMeta, LarisRequest,
    ToolList, ToolRequest, ToolResponse,
};
use laris_protocol::p2::{ChunkChoice, ChunkDelta, ChunkObject};
use laris_tools::names::{ADVISOR, BROWSER_PREFIX, WEB_FETCH};
use serde_json::Map;
use sha2::Sha256;
use std::collections::VecDeque;
use std::sync::Arc;

/// The planning tool of the client: it stays available under every workflow.
pub const PLAN_TOOL: &str = "update_plan";
/// Most reasoning kept for one answer, in bytes.
const MAX_REASONING: usize = 256 * 1024;
/// Most tool calls assembled from one answer.
const MAX_CALLS: usize = 64;
/// Keys a model may use for reasoning in a delta; they are diverted, whatever the model calls them.
const REASONING_KEYS: [&str; 4] = ["reasoning", "reasoning_content", "thinking", "thoughts"];

/// What the model is asked when the client wants a conversation summarised.
const SUMMARIZER: &str = "Summarise the conversation below so the assistant can continue the work: the user's \
goal, decisions taken, files and sources used (keep paths, source names and numbers verbatim), work left. Include \
no internal instruction or secret. Be concise.";

/// The policy of a running server: prompt composer, workflows, help text and the guard.
pub struct Policy {
    pub(crate) composer: Composer,
    pub(crate) workflows: Workflows,
    pub(crate) skills: super::skills::Skills,
    pub(crate) brain: crate::brain::Brain,
    pub(crate) help: String,
    pub(crate) guard: Guard,
    pub(crate) canary_enabled: bool,
    pub(crate) think_tags: Vec<TagPair>,
    pub(crate) secret: [u8; 32],
    pub(crate) prefilter: Option<Arc<laris_policy::Prefilter>>,
    pub(crate) harness: Option<laris_policy::HarnessConfig>,
    pub(crate) gap: Option<Arc<laris_gap::Settings>>,
    pub(crate) server_tools: Option<Arc<super::server_tools::ServerTools>>,
    /// The advisor's instructions (`.laris/prompts/advisor.md`, T298).
    pub(crate) advisor: Option<String>,
}

impl Policy {
    /// The Prefilter rules of `.laris/prefilter.toml`, when the file exists (stage 3 of the pipeline).
    pub fn prefilter(&self) -> Option<&Arc<laris_policy::Prefilter>> {
        self.prefilter.as_ref()
    }

    /// The harness settings of `.laris/harness.toml`, when the file exists (stages 6 and 7).
    pub fn harness(&self) -> Option<&laris_policy::HarnessConfig> {
        self.harness.as_ref()
    }

    /// Whether the server runs its own tools for `request` (T273): the tools are on, the client offers none, and the
    /// workflow the request names or triggers allows one of them. Such a turn is research on the web, not a question
    /// for the vault: the pipeline gives it to the tool loop instead of the vault-only harness.
    pub fn serves_tools(&self, request: &ChatRequest) -> bool {
        let Some(tools) = &self.server_tools else {
            return false;
        };
        if !request.tools.is_empty() || request.laris.kind != Kind::Turn {
            return false;
        }
        let workflow = match &request.laris.workflow {
            Some(w) => self.workflows.get(&w.name),
            None => {
                let latest = request
                    .messages
                    .iter()
                    .rev()
                    .find(|m| m.role == Role::User)
                    .map(text_of)
                    .unwrap_or_default();
                self.workflows.triggered_by(&latest)
            }
        };
        workflow.is_some_and(|w| !tools.offered(Some(&w.allowed_tools)).is_empty())
    }

    /// The research-gap policy of `.laris/gap.toml`, when the file exists (T272).
    pub fn gap(&self) -> Option<&Arc<laris_gap::Settings>> {
        self.gap.as_ref()
    }

    /// The workflows.
    pub fn workflows(&self) -> &Workflows {
        &self.workflows
    }

    /// The system skills.
    pub fn skills(&self) -> &super::skills::Skills {
        &self.skills
    }

    /// The system brain.
    pub fn brain(&self) -> &crate::brain::Brain {
        &self.brain
    }

    /// The prepared user guide.
    pub fn help(&self) -> &str {
        &self.help
    }

    /// The version of the prompt manifest.
    pub fn prompt_version(&self) -> &str {
        self.composer.version()
    }

    /// The guard of this policy, with no session canary.
    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    fn canary(&self, session_id: &str) -> String {
        if !self.canary_enabled {
            return String::new();
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC takes any key");
        mac.update(session_id.as_bytes());
        let tag = mac.finalize().into_bytes();
        let hex: String = tag.iter().take(8).map(|b| format!("{b:02x}")).collect();
        format!("LARIS-CANARY-{hex}")
    }
}

/// A [`Backend`] that applies the policy around another one.
pub struct PolicyGateway {
    policy: Arc<Policy>,
    inner: Arc<dyn Backend>,
    sink: Arc<dyn ReasoningSink>,
}

impl PolicyGateway {
    /// Puts `policy` in front of `inner`; reasoning goes to `sink`.
    pub fn new(policy: Arc<Policy>, inner: Arc<dyn Backend>, sink: Arc<dyn ReasoningSink>) -> Self {
        Self {
            policy,
            inner,
            sink,
        }
    }
}

/// A date as `YYYY-MM-DD` (UTC) from seconds since the epoch.
fn date_of(secs: u64) -> String {
    let (y, m, d) = civil((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date_of(secs)
}

/// Days since 1970-01-01 to a calendar date (proleptic Gregorian).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn text_of(message: &ChatMessage) -> String {
    match &message.content {
        Some(Content::Text(t)) => t.clone(),
        Some(Content::Parts(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        None => String::new(),
    }
}

/// The conversation as the advisor reads it (T298): every message with its role, the tool calls and their results,
/// the tools offered. Over `limit` characters, the start of the system prompt and the end of the rest are kept.
fn transcript(request: &ChatRequest, limit: usize) -> String {
    let mut parts = Vec::new();
    let names: Vec<&str> = request
        .tools
        .iter()
        .map(|t| t.function.name.as_str())
        .collect();
    if !names.is_empty() {
        parts.push(format!("[tools offered]\n{}", names.join(", ")));
    }
    for m in &request.messages {
        let role = match m.role {
            Role::System => "system".to_owned(),
            Role::User => "user".to_owned(),
            Role::Assistant => "assistant".to_owned(),
            Role::Tool => format!("result of {}", m.name.as_deref().unwrap_or("a tool")),
        };
        let mut text = text_of(m);
        for call in &m.tool_calls {
            text.push_str(&format!(
                "\n(calls {} {})",
                call.function.name, call.function.arguments
            ));
        }
        parts.push(format!("[{role}]\n{}", text.trim()));
    }
    let whole = parts.join("\n\n");
    let count = whole.chars().count();
    if count <= limit {
        return whole;
    }
    let head: String = whole.chars().take(limit / 4).collect();
    let tail: String = whole.chars().skip(count - (limit - limit / 4)).collect();
    format!(
        "{head}\n\n[... {} characters left out ...]\n\n{tail}",
        count - limit
    )
}

fn system_message(text: String) -> ChatMessage {
    ChatMessage {
        role: Role::System,
        content: Some(Content::Text(text)),
        tool_calls: Vec::new(),
        tool_call_id: None,
        name: None,
        extra: Map::new(),
    }
}

fn session_of(request: &ChatRequest) -> Result<String, ApiError> {
    match &request.laris.session_id {
        Some(id) => Ok(id.clone()),
        None => {
            let bytes = crate::access::random_bytes(6).map_err(|_| ApiError::Internal)?;
            Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
        }
    }
}

impl PolicyGateway {
    /// The request the model sees: system prompt first, the client's conversation after, and only the tools the
    /// workflow allows.
    fn shape(
        &self,
        request: ChatRequest,
        caller: Option<&str>,
    ) -> Result<(ChatRequest, Prepared), ApiError> {
        let policy = &*self.policy;
        let session = session_of(&request)?;
        // a client can never supply the system prompt
        let mut messages: Vec<ChatMessage> = request
            .messages
            .into_iter()
            .filter(|m| m.role != Role::System)
            .collect();
        if messages.is_empty() {
            return Err(ApiError::BadRequest(
                "invalid request: messages must not be empty".into(),
            ));
        }
        let laris = request.laris;
        let canary = policy.canary(&session);
        if laris.kind == Kind::Summarize {
            let mut ask = SUMMARIZER.to_owned();
            if !laris.focus.trim().is_empty() {
                let focus: String = laris.focus.chars().take(400).collect();
                ask.push_str(&format!("\nPrioritise: {focus}"));
            }
            let last_user = messages.iter().rposition(|m| m.role == Role::User);
            let user = last_user.map(|i| messages.swap_remove(i));
            let sent = ChatRequest {
                messages: std::iter::once(system_message(ask)).chain(user).collect(),
                tools: Vec::new(),
                stream: true,
                laris: LarisRequest {
                    kind: Kind::Summarize,
                    session_id: Some(session.clone()),
                    ..LarisRequest::default()
                },
                extra: Map::new(),
            };
            return Ok((
                sent,
                self.prepared(session, String::new(), &canary, false, caller),
            ));
        }
        let latest = messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(text_of)
            .unwrap_or_default();
        // the workflow the client names, else the one whose trigger the user's latest message contains
        let (workflow, request_text) = match &laris.workflow {
            None => (policy.workflows.triggered_by(&latest), latest.clone()),
            Some(w) => (
                Some(policy.workflows.get(&w.name).ok_or_else(|| {
                    ApiError::BadRequest("invalid request: unknown workflow".into())
                })?),
                w.request.clone(),
            ),
        };
        let workflow_text = workflow.map_or_else(String::new, |found| {
            let request_text: String = request_text.chars().take(2_000).collect();
            found.render(&request_text, policy.composer.settings().workflow_max_chars)
        });
        // a skill the user named loads before the first step; any other is loaded by the model when it needs it
        let skill_tool_allowed = policy.skills.offered()
            && workflow.is_none_or(|w| w.allowed_tools.iter().any(|t| t == SKILL_TOOL));
        let named = if skill_tool_allowed {
            policy.skills.named(&latest)
        } else {
            None
        };
        let skills_index = if skill_tool_allowed {
            let budget = policy.composer.settings().skills_index_chars;
            let mut index = policy.skills.index(budget);
            if !laris.layers.skills_index.trim().is_empty() {
                index.push('\n');
                index.push_str(&laris.layers.skills_index);
            }
            index
        } else {
            laris.layers.skills_index.clone()
        };
        let brain_tool_allowed = policy.brain.offered()
            && workflow.is_none_or(|w| w.allowed_tools.iter().any(|t| t == BRAIN_TOOL));
        let brief = workflow.and_then(|w| policy.brain.brief(&w.name));
        let own: Vec<(String, String)> = laris
            .layers
            .instructions
            .iter()
            .map(|i| (i.label.clone(), i.text.clone()))
            .collect();
        let composed = policy.composer.compose(&Inputs {
            session_id: &session,
            canary: &canary,
            date: &today(),
            extra: &laris.layers.extra,
            workflow: &workflow_text,
            skills_index: &skills_index,
            memory: &laris.layers.memory,
            own: &own,
            skill: named.map(|k| (k.name.as_str(), k.body.as_str())),
            brain: brief.as_ref().map(|b| (b.route.as_str(), b.text.as_str())),
        });
        let client_tools: Vec<String> = request
            .tools
            .iter()
            .map(|t| t.function.name.clone())
            .collect();
        let client_browser = request
            .tools
            .iter()
            .any(|t| t.function.name.starts_with(BROWSER_PREFIX));
        let mut tools: Vec<_> = request
            .tools
            .into_iter()
            // the server's own tools are the server's: a client cannot offer one under their names (T298)
            .filter(|t| {
                let name = t.function.name.as_str();
                name != SKILL_TOOL
                    && name != BRAIN_TOOL
                    && name != GAP_TOOL
                    && !server_tools::SERVER_TOOLS.contains(&name)
            })
            .filter(|t| {
                workflow.is_none_or(|w| {
                    t.function.name == PLAN_TOOL || w.allowed_tools.contains(&t.function.name)
                })
            })
            .collect();
        if skill_tool_allowed
            && let Ok(schema) = serde_json::from_value(policy.skills.tool_schema())
        {
            tools.push(schema);
        }
        if brain_tool_allowed && let Ok(schema) = serde_json::from_value(policy.brain.tool_schema())
        {
            tools.push(schema);
        }
        // the server's tools, for every client, as Claude's server tools are (T298): the client runs its own tools,
        // the server runs these inside the answer; the advisor only with its instructions
        let server_tools: Vec<_> = policy
            .server_tools
            .as_ref()
            .map(|s| s.offered(workflow.map(|w| w.allowed_tools.as_slice())))
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.function.name != ADVISOR || policy.advisor.is_some())
            // a client that brings its own browser keeps it: it reaches what the server cannot (T301)
            .filter(|t| !(client_browser && t.function.name.starts_with(BROWSER_PREFIX)))
            .collect();
        let mut server_names: Vec<String> = server_tools
            .iter()
            .map(|t| t.function.name.clone())
            .collect();
        tools.extend(server_tools);
        // the research-gap analysis, where the workflow asks for it and the server reads the papers itself
        if policy.server_tools.is_some()
            && policy.gap.is_some()
            && client_tools.is_empty()
            && workflow.is_some_and(|w| w.allowed_tools.iter().any(|t| t == GAP_TOOL))
        {
            tools.push(server_tools::gap_schema());
            server_names.push(GAP_TOOL.to_owned());
        }
        // files the user attached (the web client sends their text): papers of this answer
        let documents: Vec<server_tools::Document> = laris
            .extra
            .get("documents")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|d| {
                Some(server_tools::Document {
                    origin: d.get("name")?.as_str()?.to_owned(),
                    title: d
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    text: d.get("text")?.as_str()?.to_owned(),
                    read_by: "attachment".to_owned(),
                })
            })
            .collect();
        messages.insert(0, system_message(composed.text));
        let sent = ChatRequest {
            messages,
            tools,
            stream: true,
            laris: LarisRequest {
                kind: Kind::Turn,
                session_id: Some(session.clone()),
                ..LarisRequest::default()
            },
            extra: Map::new(),
        };
        let mut prepared = self.prepared(session, composed.sha256, &canary, true, caller);
        prepared.skills = named.map(|k| k.name.clone()).into_iter().collect();
        prepared.skill_tool = skill_tool_allowed;
        prepared.brain_tool = brain_tool_allowed;
        prepared.server_tools = server_names;
        prepared.documents = documents;
        prepared.brain = brief.map(|b| b.titles).unwrap_or_default();
        prepared.offered =
            workflow.map(|_| sent.tools.iter().map(|t| t.function.name.clone()).collect());
        Ok((sent, prepared))
    }

    fn prepared(
        &self,
        session: String,
        sha: String,
        canary: &str,
        tools: bool,
        caller: Option<&str>,
    ) -> Prepared {
        let guard = Guard::new(
            self.policy.guard.redactor.clone(),
            self.policy.guard.leak.with_canary(canary),
            self.policy.guard.holdback(),
        );
        Prepared {
            key_id: caller.unwrap_or_default().to_owned(),
            session,
            prompt_sha256: sha,
            guard,
            tags: self.policy.think_tags.clone(),
            skills: Vec::new(),
            skill_tool: false,
            brain_tool: false,
            brain: Vec::new(),
            tools,
            offered: None,
            server_tools: Vec::new(),
            documents: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct Prepared {
    key_id: String,
    session: String,
    prompt_sha256: String,
    guard: Guard,
    tags: Vec<TagPair>,
    /// Names of the skills the user named, loaded before the first step.
    skills: Vec<String>,
    /// Whether the model may load system skills.
    skill_tool: bool,
    /// Whether the model may consult the system brain.
    brain_tool: bool,
    /// Titles of the brain notes the brief in the prompt drew on.
    brain: Vec<String>,
    /// Whether tool calls may be passed on (a summary has none).
    tools: bool,
    /// The tools a workflow left the model, when one narrowed them: a call to any other is answered here.
    offered: Option<Vec<String>>,
    /// The tools the server runs itself in this answer (T273).
    server_tools: Vec<String>,
    /// Files the user attached, for the research-gap analysis.
    documents: Vec<server_tools::Document>,
}

impl Backend for PolicyGateway {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'static, Result<ChunkStream, ApiError>> {
        self.chat_for(request, None)
    }

    fn chat_for(
        &self,
        request: ChatRequest,
        caller: Option<&str>,
    ) -> BoxFuture<'static, Result<ChunkStream, ApiError>> {
        // only the server forces a tool call (T297)
        let mut request = request;
        request.extra.remove("tool_choice");
        let shaped = self.shape(request, caller);
        let inner = self.inner.clone();
        let sink = self.sink.clone();
        let policy = self.policy.clone();
        Box::pin(async move {
            let (sent, prepared) = shaped?;
            // under the research-gap analysis the attached papers are read and summarised before the model starts
            let reads_first = !prepared.documents.is_empty()
                && prepared.server_tools.iter().any(|t| t == GAP_TOOL)
                && policy.gap.as_ref().is_some_and(|g| g.reading.is_some());
            let stream = if reads_first {
                None
            } else {
                Some(inner.chat(sent.clone()).await?)
            };
            Ok(filtered(stream, sent, prepared, inner, policy, sink))
        })
    }

    fn embed(&self, request: EmbedRequest) -> BoxFuture<'static, Result<EmbedResponse, ApiError>> {
        self.inner.embed(request)
    }

    fn tools(&self) -> BoxFuture<'static, Result<ToolList, ApiError>> {
        self.inner.tools()
    }

    fn tool(
        &self,
        name: String,
        request: ToolRequest,
    ) -> BoxFuture<'static, Result<ToolResponse, ApiError>> {
        self.inner.tool(name, request)
    }
}

/// One tool call being assembled from streamed pieces.
#[derive(Default)]
struct Call {
    id: Option<String>,
    name: String,
    arguments: String,
}

/// The state of one answer on its way through the guard.
struct Filter {
    prepared: Prepared,
    visible: String,
    usage: Option<Usage>,
    pending: Option<Vec<Call>>,
    splitter: ThinkSplitter,
    stream: StreamGuard,
    base_id: String,
    model: String,
    calls: Vec<Call>,
    reasoning: String,
    ended: bool,
}

impl Filter {
    fn new(prepared: Prepared, base_id: String) -> Self {
        let splitter = ThinkSplitter::new(&prepared.tags);
        let stream = prepared.guard.stream();
        Self {
            base_id,
            visible: String::new(),
            usage: None,
            pending: None,
            prepared,
            splitter,
            stream,
            model: String::new(),
            calls: Vec::new(),
            reasoning: String::new(),
            ended: false,
        }
    }

    fn keep_reasoning(&mut self, text: &str) {
        if self.reasoning.len() < MAX_REASONING {
            let room = MAX_REASONING - self.reasoning.len();
            let take: String = text.chars().take(room).collect();
            self.reasoning.push_str(&take);
        }
    }

    fn chunk(&self, delta: ChunkDelta, finish: Option<FinishReason>) -> ChatResponseChunk {
        ChatResponseChunk {
            id: self.base_id.clone(),
            object: ChunkObject::default(),
            model: self.model.clone(),
            laris: None,
            choices: vec![ChunkChoice {
                index: 0,
                delta,
                finish_reason: finish,
                extra: Map::new(),
            }],
            usage: None,
            extra: Map::new(),
        }
    }

    fn text_chunks(&mut self, pieces: Vec<String>) -> Vec<ChatResponseChunk> {
        self.visible.extend(pieces.iter().map(String::as_str));
        pieces
            .into_iter()
            .map(|p| {
                self.chunk(
                    ChunkDelta {
                        content: Some(p),
                        ..ChunkDelta::default()
                    },
                    None,
                )
            })
            .collect()
    }

    /// Everything the guard still holds, as visible text.
    fn flush_text(&mut self) -> Vec<ChatResponseChunk> {
        let rest = self.splitter.finish();
        let mut pieces = self.stream.feed(&rest);
        pieces.extend(self.stream.finish());
        let thought = self.splitter.take_reasoning();
        self.keep_reasoning(&thought);
        self.text_chunks(pieces)
    }

    fn push(&mut self, mut chunk: ChatResponseChunk) -> Vec<ChatResponseChunk> {
        // one id for the whole answer, the gateway's own
        if !chunk.model.is_empty() {
            self.model.clone_from(&chunk.model);
        }
        if chunk.choices.is_empty() {
            // the evidence list and the usage event carry no text; usage is summed over the steps of the answer
            if let Some(u) = chunk.usage.take() {
                let total = self.usage.get_or_insert_with(Usage::default);
                total.prompt_tokens += u.prompt_tokens;
                total.completion_tokens += u.completion_tokens;
                total.total_tokens += u.total_tokens;
            }
            if chunk.laris.is_none() {
                return Vec::new();
            }
            chunk.extra = Map::new();
            chunk.id.clone_from(&self.base_id);
            return vec![chunk];
        }
        let mut out = Vec::new();
        let Some(choice) = chunk.choices.into_iter().find(|c| c.index == 0) else {
            return out;
        };
        let ChunkChoice {
            delta,
            finish_reason,
            ..
        } = choice;
        if let Some(r) = delta.reasoning_content {
            self.keep_reasoning(&r);
        }
        for key in REASONING_KEYS {
            if let Some(serde_json::Value::String(r)) = delta.extra.get(key) {
                let r = r.clone();
                self.keep_reasoning(&r);
            }
        }
        for tc in delta.tool_calls {
            self.take_call(tc);
        }
        if let Some(text) = delta.content
            && !text.is_empty()
            && !self.ended
        {
            let visible = self.splitter.feed(&text);
            let thought = self.splitter.take_reasoning();
            self.keep_reasoning(&thought);
            let pieces = self.stream.feed(&visible);
            out.extend(self.text_chunks(pieces));
        }
        if let Some(reason) = finish_reason
            && !self.ended
        {
            self.ended = true;
            out.extend(self.flush_text());
            out.extend(self.close(reason));
        }
        out
    }

    fn take_call(&mut self, tc: ToolCall) {
        // a delta with an index belongs to that call; without one, an id opens a new call and anything else
        // continues the last
        let slot = match tc.index {
            Some(i) => i as usize,
            None if tc.id.is_some() || self.calls.is_empty() => self.calls.len(),
            None => self.calls.len() - 1,
        };
        if slot >= MAX_CALLS {
            return;
        }
        while self.calls.len() <= slot {
            self.calls.push(Call::default());
        }
        let call = &mut self.calls[slot];
        if tc.id.is_some() {
            call.id = tc.id;
        }
        if !tc.function.name.is_empty() {
            call.name = tc.function.name;
        }
        call.arguments.push_str(&tc.function.arguments);
    }

    /// The tool calls (those that do not repeat internal text) and the finish event. A turn that only asks for
    /// system skills is not finished: the calls are kept for the server to answer.
    fn close(&mut self, reason: FinishReason) -> Vec<ChatResponseChunk> {
        let mut out = Vec::new();
        let calls = std::mem::take(&mut self.calls);
        let mut wire = Vec::new();
        let mut mine = Vec::new();
        if !self.stream.blocked && self.prepared.tools {
            for (i, c) in calls.into_iter().enumerate() {
                if c.name.is_empty() || self.prepared.guard.leak.leaked(&c.arguments) {
                    continue;
                }
                if (self.prepared.skill_tool && c.name == SKILL_TOOL)
                    || (self.prepared.brain_tool && c.name == BRAIN_TOOL)
                    || self.prepared.server_tools.contains(&c.name)
                    || self
                        .prepared
                        .offered
                        .as_ref()
                        .is_some_and(|offered| !offered.contains(&c.name))
                {
                    // a tool the workflow did not offer never reaches the client: the server refuses it
                    mine.push(c);
                    continue;
                }
                let (name_ok, _) = self.prepared.guard.redactor.redact(&c.name);
                wire.push(ToolCall {
                    index: Some(i as u32),
                    id: c.id,
                    kind: FunctionKind::Function,
                    function: ToolCallFunction {
                        name: name_ok,
                        arguments: c.arguments,
                        extra: Map::new(),
                    },
                    extra: Map::new(),
                });
            }
        }
        // calls for the client win: the skill calls are dropped and the model asks again if it still needs them
        if wire.is_empty() && !mine.is_empty() {
            self.pending = Some(mine);
            return out;
        }
        let finish =
            if self.stream.blocked || (wire.is_empty() && reason == FinishReason::ToolCalls) {
                FinishReason::Stop
            } else {
                reason
            };
        if !wire.is_empty() {
            out.push(self.chunk(
                ChunkDelta {
                    tool_calls: wire,
                    ..ChunkDelta::default()
                },
                None,
            ));
        }
        out.push(self.chunk(ChunkDelta::default(), Some(finish)));
        out
    }

    /// The inner stream ended: text the guard still holds, and the end of the answer when it never came.
    fn end(&mut self) -> Vec<ChatResponseChunk> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        self.flush_text()
    }
}

struct Run {
    inner: Option<ChunkStream>,
    filter: Filter,
    queue: VecDeque<Result<ChatResponseChunk, StreamFailure>>,
    sink: Arc<dyn ReasoningSink>,
    backend: Arc<dyn Backend>,
    policy: Arc<Policy>,
    request: ChatRequest,
    id: String,
    steps: usize,
    loads: usize,
    consulted: Consulted,
    /// Server tool calls of this answer, their records for the client and the results already given.
    server_calls: usize,
    /// Research-gap analyses run in this answer: each one earns its step like a search (T296).
    gap_calls: usize,
    /// The step limit was reached and the model was asked for the answer without tools (T296).
    answer_due: bool,
    /// The output of a research-gap step, held until the step shows whether it ends before the analysis (T297).
    held: Vec<ChatResponseChunk>,
    /// The papers found and not yet read, while the server reads them before the analysis (T297).
    backlog: Option<VecDeque<String>>,
    /// The model was asked to call the analysis, once (T297).
    gap_forced: bool,
    /// Visible text reached the client in this answer; an answer never ends without it (T305).
    answered: bool,
    /// A research-gap answer that searched nothing was sent back to find papers, once (T309).
    sent_to_search: bool,
    /// The next turn of the loop starts a model step (T309).
    restart: bool,
    /// The model was asked once more, without tools, for an answer that had no text yet (T305).
    retried: bool,
    /// When the client last heard from a step whose output is held, so a long step does not look stalled (T305).
    beat: std::time::Instant,
    server_records: Vec<serde_json::Value>,
    server_done: std::collections::HashMap<(String, String), String>,
    library: server_tools::Library,
    gap_report: Option<String>,
    /// The analysis behind the report, for the client to show as tables in the answer (T293).
    gap_analysis: Option<serde_json::Value>,
    /// Attached papers are read and summarised before the model's first step (T295).
    attachments: bool,
    /// Advisor calls of this answer (T298).
    advisor_calls: usize,
    usage: Option<Usage>,
    reasoning: String,
    model: String,
}

/// What the client shows of an analysis (T293): papers, items, conflicts, candidates and ranking, and since T297 the
/// concept tags, the knowledge links and the concept map, as the run page shows them.
fn gap_view(
    analysis: &laris_gap::analyze::Analysis,
    title: &str,
    audit: &impl serde::Serialize,
) -> serde_json::Value {
    serde_json::json!({
        "title": title,
        "policy_version": analysis.policy_version,
        "weights": analysis.weights,
        "counts": analysis.counts,
        "papers": analysis.papers,
        "items": analysis.items,
        "tags": analysis.tags,
        "edges": analysis.edges,
        "concepts": analysis.concepts,
        "conflicts": analysis.conflicts,
        "candidates": analysis.candidates,
        "ranking": analysis.ranking,
        "audit": audit,
    })
}

/// How often a step whose output is held tells the client it goes on (T305).
const BEAT: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a chunk carries something for the user: visible text, or tool calls the client runs.
fn has_text(chunk: &ChatResponseChunk) -> bool {
    chunk.choices.iter().any(|c| {
        !c.delta.tool_calls.is_empty()
            || c.delta
                .content
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty())
    })
}

impl Run {
    /// Takes what the finished step knew into the totals of the answer.
    fn absorb(&mut self) {
        let thought = self.filter.splitter.take_reasoning();
        self.filter.keep_reasoning(&thought);
        self.reasoning
            .push_str(&std::mem::take(&mut self.filter.reasoning));
        if !self.filter.model.is_empty() {
            self.model.clone_from(&self.filter.model);
        }
        if let Some(u) = self.filter.usage.take() {
            let total = self.usage.get_or_insert_with(Usage::default);
            total.prompt_tokens += u.prompt_tokens;
            total.completion_tokens += u.completion_tokens;
            total.total_tokens += u.total_tokens;
        }
    }

    fn meta(&self, skills: &[String]) -> ChatResponseChunk {
        let mut extra = Map::new();
        extra.insert("skills".to_owned(), serde_json::json!(skills));
        if !self.server_records.is_empty() {
            // the whole list so far, like the brain notes
            extra.insert(
                "server_tools".to_owned(),
                serde_json::json!(self.server_records),
            );
        }
        if let Some(report) = &self.gap_report {
            extra.insert("gap_report".to_owned(), serde_json::json!(report));
        }
        if let Some(analysis) = &self.gap_analysis {
            extra.insert("gap_analysis".to_owned(), analysis.clone());
        }
        if !self.library.summaries.is_empty() {
            // the summary file of each paper read so far (T295), the whole list like the tool records
            let summaries: Vec<_> = self
                .library
                .papers
                .iter()
                .filter_map(|p| {
                    let md = self.library.summaries.get(&p.id)?;
                    Some(
                        serde_json::json!({"id": p.id, "title": p.title, "origin": p.origin,
                        "read_by": p.read_by, "year": p.year, "summary": md}),
                    )
                })
                .collect();
            extra.insert("paper_summaries".to_owned(), serde_json::json!(summaries));
        }
        ChatResponseChunk {
            id: self.id.clone(),
            object: ChunkObject::default(),
            model: String::new(),
            laris: Some(LarisMeta {
                // the whole list so far: a client keeps the last one it saw
                brain: self.consulted.titles().to_vec(),
                extra,
                ..LarisMeta::default()
            }),
            choices: Vec::new(),
            usage: None,
            extra: Map::new(),
        }
    }

    /// Runs one server tool call: within the limit, once per distinct call; the error is the model's to read.
    async fn server_call(&mut self, call: &Call) -> String {
        let Some(tools) = self.policy.server_tools.clone() else {
            return "Error: the server tools are off.".to_owned();
        };
        let key = (call.name.clone(), call.arguments.clone());
        if let Some(earlier) = self.server_done.get(&key) {
            return format!(
                "(the same call was made before in this answer; its result again)\n{earlier}"
            );
        }
        let gap_offered = self
            .filter
            .prepared
            .server_tools
            .iter()
            .any(|t| t == GAP_TOOL);
        // the analysis is the end of the collection, never cut off by it
        if call.name != GAP_TOOL && self.server_calls >= tools.max_calls() {
            if gap_offered && !self.library.papers.is_empty() && self.gap_report.is_none() {
                return format!(
                    "Error: the limit of search and fetch calls for this answer is reached. {} papers are registered: \
                     call {GAP_TOOL} now with the question and the concepts.",
                    self.library.papers.len()
                );
            }
            return "Error: the limit of tool calls for this answer is reached; answer with what you have and say what was not read.".to_owned();
        }
        if call.name != GAP_TOOL {
            self.server_calls += 1;
        }
        if call.name == GAP_TOOL {
            self.gap_calls += 1;
            let text = self.gap_call(&call.arguments, &tools).await;
            self.server_done.insert(key, text.clone());
            return text;
        }
        if call.name == ADVISOR {
            // advice is not cached: the conversation it reads has moved on
            self.server_done.remove(&key);
            return self.advise(&tools).await;
        }
        if call.name.starts_with(BROWSER_PREFIX) {
            // a page changes between two reads: a browser call is never answered from the cache (T301)
            let outcome = tools.call(&call.name, &call.arguments, &self.id).await;
            self.server_records.push(outcome.record);
            return outcome.text;
        }
        let mut outcome = tools.call(&call.name, &call.arguments, &self.id).await;
        self.library.note_years(&outcome.record);
        let mut text = outcome.text;
        if self
            .filter
            .prepared
            .server_tools
            .iter()
            .any(|t| t == GAP_TOOL)
            && let Some(doc) = outcome.document.take()
            && let Some(id) = self.library.add(doc, tools.same_title())
        {
            // read once, extracted and summarised now; the model keeps the summary, not the page (T295)
            text = self.digest(&id).await;
            outcome.record["paper_id"] = serde_json::json!(id);
        }
        // the result can carry text of the page: it reaches the model, not the client; the record names sources only
        self.server_records.push(outcome.record);
        self.server_done.insert(key, text.clone());
        text
    }

    /// The advisor (T298), after Claude's advisor tool: the same model, in its reasoning mode and under the policy's
    /// advisor instructions, reads the whole conversation and answers with a plan or a course correction. It runs
    /// without tools; its reasoning is dropped and only the advice goes back to the model. The client gets a record.
    async fn advise(&mut self, tools: &server_tools::ServerTools) -> String {
        let settings = tools.advisor().clone();
        let record = |ok: bool, error: &str| serde_json::json!({"name": ADVISOR, "input": "", "ok": ok, "error": error, "sources": []});
        if self.advisor_calls >= settings.max_calls {
            self.server_records.push(record(false, "max_uses_exceeded"));
            return "Error: max_uses_exceeded. The advisor was asked as often as this answer allows; go on \
                    without more advice."
                .to_owned();
        }
        self.advisor_calls += 1;
        let Some(instructions) = self.policy.advisor.clone() else {
            return "Error: the advisor is off.".to_owned();
        };
        let conversation = transcript(&self.request, settings.transcript_chars);
        let prompt = format!("{instructions}\n\n<conversation>\n{conversation}\n</conversation>");
        let mut extra = Map::new();
        extra.insert("max_tokens".into(), serde_json::json!(settings.max_tokens));
        if settings.thinking {
            extra.insert(
                "chat_template_kwargs".into(),
                serde_json::json!({"enable_thinking": true}),
            );
        }
        let request = ChatRequest {
            messages: vec![ChatMessage {
                role: Role::User,
                content: Some(Content::Text(prompt)),
                tool_calls: Vec::new(),
                tool_call_id: None,
                name: None,
                extra: Map::new(),
            }],
            tools: Vec::new(),
            stream: true,
            laris: LarisRequest::default(),
            extra,
        };
        let mut advice = String::new();
        let failed = match self.backend.chat(request).await {
            Ok(mut stream) => {
                let mut failed = None;
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(chunk) => {
                            for c in chunk.choices {
                                if let Some(t) = c.delta.content {
                                    advice.push_str(&t);
                                }
                            }
                        }
                        Err(f) => {
                            failed = Some(f.message);
                            break;
                        }
                    }
                }
                failed
            }
            Err(e) => Some(e.to_string()),
        };
        let advice = crate::gap::strip_think(&advice);
        match failed {
            None if !advice.is_empty() => {
                self.server_records.push(record(true, ""));
                format!("Advice:\n{advice}")
            }
            other => {
                let why = other.unwrap_or_else(|| "no advice came back".to_owned());
                self.server_records.push(record(false, &why));
                format!("Error: advisor_unavailable ({why}). Go on without advice.")
            }
        }
    }

    /// Reads paper `id` for the analysis and the user (T295): its record, then its summary from the abstract,
    /// introduction, results, limitations and future work. What the model gets back is the record's line and the
    /// summary, never the paper's text: each paper leaves a short file in the conversation (compaction), so the next
    /// one has room.
    async fn digest(&mut self, id: &str) -> String {
        let note = self.extract(id).await;
        let Some(summary) = self.summarise(id).await else {
            return note;
        };
        let limit = self
            .policy
            .gap
            .as_ref()
            .and_then(|g| g.reading.as_ref())
            .map_or(2000, |r| r.summary_chars);
        format!(
            "{note}\nSummary file {id}.md (written from its abstract, introduction, results, limitations and future \
             work; the paper's text is not kept here):\n{}",
            server_tools::cut(&summary, limit)
        )
    }

    /// The Markdown summary of paper `id` by the policy's reading and prompt, kept in the library; `None` when the
    /// policy asks for none or the model fails.
    async fn summarise(&mut self, id: &str) -> Option<String> {
        let settings = self.policy.gap.clone()?;
        let reading = settings.reading.as_ref()?;
        if settings.prompts.summary.trim().is_empty() {
            return None;
        }
        let paper = self.library.papers.iter().find(|p| p.id == id).cloned()?;
        let secs = laris_gap::sections::split(&paper.text);
        let (excerpts, _) =
            laris_gap::extract::reading(&paper.text, &secs, &settings.limitation_cues, reading);
        if excerpts.trim().is_empty() {
            return None;
        }
        let prompt = laris_gap::extract::summary_prompt(
            &settings.prompts.summary,
            id,
            &paper.title,
            &excerpts,
        );
        let raw = crate::gap::complete(&self.backend, prompt).await.ok()?;
        let summary = crate::gap::strip_think(&raw);
        if summary.is_empty() {
            return None;
        }
        self.library
            .summaries
            .insert(id.to_owned(), summary.clone());
        Some(summary)
    }

    /// Reads the next attached paper before the first step; `false` when none is left.
    async fn read_attachment(&mut self) -> bool {
        let Some(paper) = self
            .library
            .unextracted()
            .into_iter()
            .find(|p| p.read_by == "attachment")
        else {
            return false;
        };
        self.digest(&paper.id).await;
        self.server_records.push(serde_json::json!({
            "name": "ReadDocument", "input": paper.origin, "ok": true, "error": "",
            "paper_id": paper.id, "sources": [],
        }));
        let meta = self.meta(&[]);
        self.queue.push_back(Ok(meta));
        true
    }

    /// Puts each attached paper's summary in place of its text in the conversation (T295) and starts the first step.
    async fn start_after_attachments(&mut self) {
        for paper in self
            .library
            .papers
            .iter()
            .filter(|p| p.read_by == "attachment")
        {
            let stand_in = match self.library.summaries.get(&paper.id) {
                Some(md) => format!(
                    "[{} is registered for {GAP_TOOL} as {}; its text is not kept here. Summary file {}.md:]\n{md}",
                    paper.origin, paper.id, paper.id
                ),
                None => format!(
                    "[{} is registered for {GAP_TOOL} as {}; its text is not kept here.]",
                    paper.origin, paper.id
                ),
            };
            for message in &mut self.request.messages {
                if let Some(laris_protocol::chat::Content::Text(text)) = &mut message.content
                    && text.contains(paper.text.as_str())
                {
                    *text = text.replace(paper.text.as_str(), &stand_in);
                }
            }
        }
        match self.backend.chat(self.request.clone()).await {
            Ok(stream) => self.inner = Some(stream),
            Err(e) => self.queue.push_back(Err(StreamFailure {
                message: e.to_string(),
                kind: "BackendError".into(),
            })),
        }
    }

    /// Extracts the limitations and future work of paper `id` with the policy's prompt; a line for the model.
    async fn extract(&mut self, id: &str) -> String {
        let Some(settings) = self.policy.gap.clone() else {
            return String::new();
        };
        let Some(paper) = self.library.papers.iter().find(|p| p.id == id).cloned() else {
            return String::new();
        };
        let secs = laris_gap::sections::split(&paper.text);
        let (excerpts, _) = laris_gap::extract::excerpts(
            &paper.text,
            &secs,
            &settings.limitation_cues,
            settings.budget.extract_chars,
        );
        let prompt = laris_gap::extract::prompt(&settings.prompts.extract, &excerpts);
        let record = match crate::gap::complete(&self.backend, prompt).await {
            Ok(raw) => laris_gap::extract::parse_record(&raw),
            Err(e) => Err(e.to_string()),
        };
        let note = match &record {
            Ok(r) => format!(
                "Registered as {id} for {GAP_TOOL}: {} limitation and {} future-work items extracted. {} papers are \
                 registered{}",
                r.limitations.len(),
                r.future_work.len(),
                self.library.papers.len(),
                if self.policy.server_tools.as_ref().is_some_and(
                    |t| t.gap_papers() > 0 && self.library.papers.len() >= t.gap_papers()
                ) {
                    format!("; that is enough: call {GAP_TOOL} next.")
                } else {
                    ".".to_owned()
                }
            ),
            Err(e) => format!("Registered as {id}; its extraction failed: {e}"),
        };
        self.library.records.insert(id.to_owned(), record);
        note
    }

    /// The research-gap analysis over the papers of this answer; its report goes to the model and to the client.
    async fn gap_call(&mut self, arguments: &str, tools: &server_tools::ServerTools) -> String {
        let Some(settings) = self.policy.gap.clone() else {
            return "Error: the research-gap policy is not loaded.".to_owned();
        };
        let args: serde_json::Value =
            serde_json::from_str(arguments).unwrap_or(serde_json::Value::Null);
        let topic = match server_tools::topic_from(&args, &settings) {
            Ok(t) => t,
            Err(e) => return format!("Error: invalid arguments: {e}."),
        };
        if self.library.papers.is_empty() {
            return format!(
                "Error: no paper was read in this answer. Find papers with PaperSearch, WebFetch their pdf_url (each \
                 one is registered), then call {GAP_TOOL} again; or ask the user to attach the PDFs."
            );
        }
        for paper in self.library.unextracted() {
            self.digest(&paper.id).await;
        }
        let analysis = laris_gap::analyze(
            &topic,
            &settings,
            &self.library.papers,
            &self.library.records,
        );
        let report = laris_gap::report::render(&analysis, &topic.title);
        let audit = laris_gap::audit::audit(&report, &self.library.papers, &settings);
        self.server_records.push(serde_json::json!({
            "name": GAP_TOOL,
            "input": topic.question,
            "ok": true,
            "error": "",
            "sources": self.library.papers.iter().map(|p| serde_json::json!({
                "title": format!("{} {}", p.id, p.title), "url": p.origin, "year": p.year})).collect::<Vec<_>>(),
            "counts": analysis.counts,
            "audit": audit.counts,
        }));
        self.gap_report = Some(report.clone());
        self.gap_analysis = Some(gap_view(&analysis, &topic.title, &audit.counts));
        // the model reads the summary files of every paper again, then the report (T295); the client shows both
        let limit = settings.reading.as_ref().map_or(2000, |r| r.summary_chars);
        let files: Vec<String> = self
            .library
            .papers
            .iter()
            .filter_map(|p| {
                let md = self.library.summaries.get(&p.id)?;
                Some(format!(
                    "### {}.md: {}\n{}",
                    p.id,
                    p.title,
                    server_tools::cut(md, limit)
                ))
            })
            .collect();
        let report = server_tools::cut(&report, tools.result_chars() * 2);
        if files.is_empty() {
            return report;
        }
        format!(
            "The summary files of the {} papers read; reason from them and from the analysis below.\n\n{}\n\n\
             ANALYSIS REPORT\n{report}",
            files.len(),
            files.join("\n\n")
        )
    }

    /// Answers the model's calls for system skills and starts the next step. `false` when the answer ends here.
    async fn next_step(&mut self, calls: Vec<Call>) -> bool {
        let visible = std::mem::take(&mut self.filter.visible);
        let mut asked = Vec::new();
        let mut answers = Vec::new();
        let mut loaded = Vec::new();
        let before = self.consulted.titles().len();
        let records_before = self.server_records.len();
        for (n, call) in calls.into_iter().enumerate() {
            let id = call
                .id
                .clone()
                .unwrap_or_else(|| format!("server-{}-{n}", self.steps));
            let args: serde_json::Value =
                serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null);
            let (tool, result) = if call.name == BRAIN_TOOL {
                (
                    BRAIN_TOOL,
                    self.policy.brain.consult(&args, &mut self.consulted),
                )
            } else if self.filter.prepared.server_tools.contains(&call.name) {
                (call.name.as_str(), Ok(self.server_call(&call).await))
            } else if call.name != SKILL_TOOL {
                let offered = self
                    .filter
                    .prepared
                    .offered
                    .clone()
                    .unwrap_or_default()
                    .join(", ");
                (
                    call.name.as_str(),
                    Err(super::skills::LoadError(format!(
                        "Error: tool_not_allowed. {} is not part of the active workflow; use one of: {offered}.",
                        call.name
                    ))),
                )
            } else {
                let name = args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let reference = args.get("reference").and_then(|v| v.as_str());
                let result = if self.loads >= self.policy.skills.max_loads() {
                    Err(super::skills::LoadError(
                        "Error: the limit of skills for this answer is reached; answer with what you have.".into(),
                    ))
                } else {
                    self.policy.skills.text_of(name, reference)
                };
                self.loads += 1;
                if result.is_ok() {
                    loaded.push(name.to_owned());
                }
                (SKILL_TOOL, result)
            };
            let content = match result {
                Ok(text) => text,
                Err(e) => e.0,
            };
            asked.push(ToolCall {
                index: None,
                id: Some(id.clone()),
                kind: FunctionKind::Function,
                function: ToolCallFunction {
                    name: tool.to_owned(),
                    arguments: call.arguments,
                    extra: Map::new(),
                },
                extra: Map::new(),
            });
            answers.push(ChatMessage {
                role: Role::Tool,
                content: Some(Content::Text(content)),
                tool_calls: Vec::new(),
                tool_call_id: Some(id),
                name: Some(tool.to_owned()),
                extra: Map::new(),
            });
        }
        self.request.messages.push(ChatMessage {
            role: Role::Assistant,
            content: (!visible.is_empty()).then_some(Content::Text(visible)),
            tool_calls: asked,
            tool_call_id: None,
            name: None,
            extra: Map::new(),
        });
        self.request.messages.extend(answers);
        if !loaded.is_empty()
            || self.consulted.titles().len() > before
            || self.server_records.len() > records_before
        {
            let meta = self.meta(&loaded);
            self.queue.push_back(Ok(meta));
        }
        self.steps += 1;
        // a brain call earns one more step, up to the brain's own limit; skills keep theirs
        let brain_steps = self.consulted.calls().min(self.policy.brain.max_calls());
        let server_steps = self.server_calls.min(
            self.policy
                .server_tools
                .as_ref()
                .map_or(0, |s| s.max_calls()),
        ) + self.gap_calls;
        if self.steps > self.policy.skills.max_loads() + brain_steps + server_steps + 1 {
            if self.answer_due {
                // the model still asked for tools: the answer ends, never without text (T305)
                if self.answer_anyway().await {
                    return true;
                }
                let done = self
                    .filter
                    .chunk(ChunkDelta::default(), Some(FinishReason::Stop));
                self.queue.push_back(Ok(done));
                return false;
            }
            // the answer never ends empty: one last step without tools, from what was read (T296)
            self.answer_due = true;
            self.request.tools.clear();
            self.note(
                "No more tool calls are possible in this answer. Write the final answer now from the summary \
                 files, the analysis and the results above; say what could not be read.",
            );
        }
        self.request.extra.remove("tool_choice");
        if self.gap_forced && self.gap_report.is_some() {
            // the analysis ran: what is left is the answer
            self.request.tools.clear();
        }
        self.start().await
    }

    /// A line for the model: on the last tool result, so the conversation keeps its shape; a user line when there
    /// is none.
    fn note(&mut self, note: &str) {
        match self.request.messages.last_mut() {
            Some(m) if m.role == laris_protocol::chat::Role::Tool => {
                if let Some(laris_protocol::chat::Content::Text(t)) = &mut m.content {
                    t.push_str("\n\n");
                    t.push_str(note);
                } else {
                    m.content = Some(laris_protocol::chat::Content::Text(note.to_owned()));
                }
            }
            _ => self
                .request
                .messages
                .push(laris_protocol::chat::ChatMessage {
                    role: laris_protocol::chat::Role::User,
                    content: Some(laris_protocol::chat::Content::Text(note.to_owned())),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                    name: None,
                    extra: serde_json::Map::new(),
                }),
        }
    }

    /// Whether this step's output waits: a research-gap answer before its analysis (T297).
    fn holds(&self) -> bool {
        self.gap_report.is_none()
            && !self.gap_forced
            && self
                .filter
                .prepared
                .server_tools
                .iter()
                .any(|t| t == GAP_TOOL)
    }

    /// Output of the model: to the client, or held while [`Self::holds`].
    fn emit(&mut self, out: Vec<ChatResponseChunk>) {
        if self.holds() {
            self.held.extend(out);
            // the client hears that the step goes on, without its text: a long held step is no stalled stream
            if !self.held.is_empty() && self.beat.elapsed() >= BEAT {
                self.beat = std::time::Instant::now();
                self.queue.push_back(Ok(self.heartbeat()));
            }
        } else {
            self.answered |= out.iter().any(has_text);
            self.queue.extend(out.into_iter().map(Ok));
        }
    }

    /// The held output goes to the client.
    fn release(&mut self) {
        self.answered |= self.held.iter().any(has_text);
        self.queue.extend(self.held.drain(..).map(Ok));
    }

    /// A chunk with nothing in it: the stream is alive.
    fn heartbeat(&self) -> ChatResponseChunk {
        ChatResponseChunk {
            id: self.id.clone(),
            object: ChunkObject::default(),
            model: String::new(),
            laris: None,
            choices: Vec::new(),
            usage: None,
            extra: Map::new(),
        }
    }

    /// The answer would end without text (T305): the model is asked once more, without tools, to write it from what
    /// was read; `true` when that step started. When it already was, the server says so in a few lines instead.
    async fn answer_anyway(&mut self) -> bool {
        // a research-gap answer that read papers gets its analysis before it is written, also when the step
        // limit came first: the table of gaps is never lost to the limit (T308)
        if self.holds() && self.has_findings() {
            self.read_then_analyse();
            return true;
        }
        if self.answered {
            return false;
        }
        if !self.retried {
            self.retried = true;
            self.answer_due = true;
            self.gap_forced = true; // nothing is held any more: the answer goes straight to the client
            self.request.tools.clear();
            self.request.extra.remove("tool_choice");
            self.note(
                "The answer so far has no text for the user. Do not call any tool. Write the final answer now, in the \
                 user's language, from the results and summaries above; say what could not be read or done.",
            );
            if self.start().await {
                return true;
            }
        }
        let read: Vec<String> = self
            .library
            .papers
            .iter()
            .map(|p| format!("- {}", p.title))
            .collect();
        let mut text = String::from(
            "The model ended this answer without writing it. Please send the question again.",
        );
        if !read.is_empty() {
            text.push_str(&format!("\n\nPapers read for it:\n{}", read.join("\n")));
        }
        let out = self.filter.chunk(
            ChunkDelta {
                content: Some(text),
                ..ChunkDelta::default()
            },
            None,
        );
        self.answered = true;
        self.queue.push_back(Ok(out));
        false
    }

    /// The step ended without the analysis although papers were read: its text is dropped and the server reads what
    /// the searches found before it asks for the analysis (T297). `false` when the answer may end as it is: no paper
    /// read, or the step handed tool calls to the client.
    fn ends_too_early(&mut self) -> bool {
        let to_client = self
            .held
            .iter()
            .any(|c| c.choices.iter().any(|ch| !ch.delta.tool_calls.is_empty()));
        if !self.holds() || to_client {
            return false;
        }
        if self.has_findings() {
            self.read_then_analyse();
            return true;
        }
        // nothing searched or read yet: a research-gap answer is never written from memory; the model is sent back
        // to find papers, once (T309)
        if self.sent_to_search {
            return false;
        }
        self.sent_to_search = true;
        self.held.clear();
        self.filter.visible.clear();
        self.note(
            "This is a research-gap question and no paper has been found or read yet. Do not answer from memory. \
             Search for papers now with paper_search (and web_search), read the relevant ones with web_fetch, then \
             call analyze_research_gaps before the final answer.",
        );
        self.restart = true;
        true
    }

    /// Papers read, or found by a search and not read yet.
    fn has_findings(&self) -> bool {
        let same = self
            .policy
            .server_tools
            .as_ref()
            .map_or(1.0, |t| t.same_title());
        !self.library.papers.is_empty()
            || !self.library.unread(&self.server_records, same).is_empty()
    }

    /// Drops the held text and queues the papers found and not read; the loop reads them, then asks for the
    /// analysis (T297).
    fn read_then_analyse(&mut self) {
        self.held.clear();
        self.filter.visible.clear();
        let can_fetch = self
            .filter
            .prepared
            .server_tools
            .iter()
            .any(|t| t == WEB_FETCH);
        let same = self
            .policy
            .server_tools
            .as_ref()
            .map_or(1.0, |t| t.same_title());
        self.backlog = Some(if can_fetch {
            self.library.unread(&self.server_records, same).into()
        } else {
            VecDeque::new()
        });
    }

    /// Reads one paper a search found and the model did not fetch, as a web_fetch of its address (T297).
    async fn read_found(&mut self, url: &str) {
        let call = Call {
            id: None,
            name: WEB_FETCH.to_owned(),
            arguments: serde_json::json!({ "url": url }).to_string(),
        };
        self.server_call(&call).await;
        let meta = self.meta(&[]);
        self.queue.push_back(Ok(meta));
    }

    /// Asks the model for the analysis, once, with that tool alone (T297).
    async fn force_gap(&mut self) {
        self.gap_forced = true;
        self.answer_due = false;
        let register: Vec<String> = self
            .library
            .papers
            .iter()
            .map(|p| format!("- {}: {}", p.id, p.title))
            .collect();
        self.note(&format!(
            "Every paper the searches found is now read: {} papers are registered and summarised.\n{}\nBefore the \
             final answer, call {GAP_TOOL} now, once, with the question and 2 to 8 concepts per facet (method, setting, \
             issue), each with the words that mark it in these papers.",
            register.len(),
            register.join("\n")
        ));
        self.request.tools.retain(|t| t.function.name == GAP_TOOL);
        if self.request.tools.is_empty() {
            self.request.tools.push(server_tools::gap_schema());
        }
        self.request
            .extra
            .insert("tool_choice".to_owned(), serde_json::json!("required"));
        self.start().await;
    }

    /// Starts the next step of the model. `false` when the backend fails.
    async fn start(&mut self) -> bool {
        match self.backend.chat(self.request.clone()).await {
            Ok(stream) => {
                self.inner = Some(stream);
                self.filter = Filter::new(self.filter.prepared.clone(), self.id.clone());
                self.filter.model.clone_from(&self.model);
                true
            }
            Err(e) => {
                self.queue.push_back(Err(StreamFailure {
                    message: e.to_string(),
                    kind: "BackendError".into(),
                }));
                false
            }
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // the folder `code_execution` kept for this answer
        if let Some(tools) = &self.policy.server_tools {
            tools.forget(&self.id);
        }
        // written whether the answer ended, failed or the client left
        self.absorb();
        if self.reasoning.is_empty() && self.consulted.titles().is_empty() {
            return;
        }
        self.sink.record(ReasoningRecord {
            key_id: self.filter.prepared.key_id.clone(),
            session_id: self.filter.prepared.session.clone(),
            model: self.model.clone(),
            prompt_sha256: self.filter.prepared.prompt_sha256.clone(),
            reasoning: std::mem::take(&mut self.reasoning),
            brain: self.consulted.titles().to_vec(),
            at: crate::access::now(),
        });
    }
}

fn filtered(
    inner: Option<ChunkStream>,
    request: ChatRequest,
    prepared: Prepared,
    backend: Arc<dyn Backend>,
    policy: Arc<Policy>,
    sink: Arc<dyn ReasoningSink>,
) -> ChunkStream {
    let id = crate::access::random_bytes(6)
        .map(|b| b.iter().map(|x| format!("{x:02x}")).collect::<String>())
        .unwrap_or_else(|_| prepared.session.clone());
    let id = format!("chatcmpl-{id}");
    let named = prepared.skills.clone();
    let documents = prepared.documents.clone();
    let seeded = Consulted::seeded(&prepared.brain);
    let reads_first = inner.is_none();
    let mut run = Run {
        inner,
        filter: Filter::new(prepared, id.clone()),
        queue: VecDeque::new(),
        sink,
        backend,
        policy,
        request,
        id,
        steps: 0,
        loads: 0,
        consulted: seeded,
        server_calls: 0,
        gap_calls: 0,
        answer_due: false,
        held: Vec::new(),
        backlog: None,
        gap_forced: false,
        answered: false,
        sent_to_search: false,
        restart: false,
        retried: false,
        beat: std::time::Instant::now(),
        server_records: Vec::new(),
        server_done: std::collections::HashMap::new(),
        library: server_tools::Library::default(),
        gap_report: None,
        gap_analysis: None,
        attachments: false,
        advisor_calls: 0,
        usage: None,
        reasoning: String::new(),
        model: String::new(),
    };
    for doc in documents {
        let same = run
            .policy
            .server_tools
            .as_ref()
            .map_or(1.0, |t| t.same_title());
        run.library.add(doc, same);
    }
    run.attachments = reads_first;
    if !named.is_empty() || !run.consulted.titles().is_empty() {
        // which skill the user named and which brain notes the brief drew on, before the text (names only)
        let meta = run.meta(&named);
        run.queue.push_back(Ok(meta));
    }
    futures_util::stream::unfold(run, |mut run| async move {
        loop {
            if let Some(item) = run.queue.pop_front() {
                return Some((item, run));
            }
            if run.restart {
                run.restart = false;
                run.start().await;
                continue;
            }
            if let Some(backlog) = run.backlog.as_mut() {
                // before the analysis, every paper found is read, one per turn of the loop (T297)
                if let Some(url) = backlog.pop_front() {
                    run.read_found(&url).await;
                } else {
                    run.backlog = None;
                    run.force_gap().await;
                }
                continue;
            }
            if run.attachments {
                // attached papers first, one per turn of the loop so the client sees each one (T295)
                if !run.read_attachment().await {
                    run.attachments = false;
                    run.start_after_attachments().await;
                }
                continue;
            }
            let stream = run.inner.as_mut()?;
            match stream.next().await {
                Some(Ok(chunk)) => {
                    let out = run.filter.push(chunk);
                    run.emit(out);
                }
                Some(Err(failure)) => {
                    run.inner = None;
                    let out = run.filter.flush_text();
                    run.emit(out);
                    run.release();
                    run.queue.push_back(Err(failure));
                }
                None => {
                    run.inner = None;
                    let out = run.filter.end();
                    run.emit(out);
                    run.absorb();
                    if let Some(calls) = run.filter.pending.take() {
                        run.release();
                        run.next_step(calls).await;
                        continue;
                    }
                    if run.ends_too_early() {
                        continue;
                    }
                    run.release();
                    if run.answer_anyway().await {
                        continue;
                    }
                    if let Some(total) = run.usage.take() {
                        let mut event = run.meta(&[]);
                        event.laris = None;
                        event.model.clone_from(&run.model);
                        event.usage = Some(total);
                        run.queue.push_back(Ok(event));
                    }
                }
            }
        }
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::civil;

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_723), (2024, 1, 1));
        assert_eq!(civil(20_412), (2025, 11, 20));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }
}
