//! A browser for pages built by scripts (T299): `web_fetch` asks a Playwright MCP server over HTTP (streamable HTTP
//! transport, one session per page) when a page's HTML holds almost no text. The browser runs in its own container
//! with its own honest `User-Agent`; the server checks every address it is given and every address it lands on.

use laris_model_client::check_url;
use laris_protocol::ToolSchema;
use laris_tools::{
    BrowserTools, PageRenderer, RemoteTools, Rendered, ToolError, WebTransport, function_schema,
};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Duration;

/// What the page shows, read in the page itself.
const READ_PAGE: &str = "() => ({url: location.href, title: document.title, text: document.body ? document.body.innerText : ''})";

/// The server's name in the browser's tool names (`mcp__playwright__browser_click`).
const SERVER: &str = "playwright";

/// One MCP session with a Playwright server over HTTP (streamable HTTP transport).
#[derive(Clone)]
struct McpHttp {
    endpoint: String,
    client: reqwest::Client,
}

impl McpHttp {
    fn new(endpoint: &str, timeout: Duration) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("browser: {e}"))?;
        Ok(Self {
            endpoint: endpoint.trim().to_owned(),
            client,
        })
    }

    async fn send(
        &self,
        session: Option<&str>,
        body: &Value,
    ) -> Result<(Option<String>, Value), ToolError> {
        let mut request = self
            .client
            .post(&self.endpoint)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(body);
        if let Some(id) = session {
            request = request.header("Mcp-Session-Id", id);
        }
        let response = request
            .send()
            .await
            .map_err(|e| unavailable(&e.to_string()))?;
        if !response.status().is_success() {
            return Err(unavailable(&format!(
                "the browser answered {}",
                response.status()
            )));
        }
        let id = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let text = response
            .text()
            .await
            .map_err(|e| unavailable(&e.to_string()))?;
        Ok((id, message_of(&text)))
    }

    /// Opens a session.
    async fn open(&self) -> Result<String, ToolError> {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "laris-server", "version": env!("CARGO_PKG_VERSION")}}});
        let (session, _) = self.send(None, &hello).await?;
        let session = session.ok_or_else(|| unavailable("the browser gave no session"))?;
        self.send(
            Some(&session),
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        )
        .await
        .ok();
        Ok(session)
    }

    /// The raw JSON-RPC answer of `method`.
    async fn request(
        &self,
        session: &str,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, ToolError> {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        Ok(self.send(Some(session), &body).await?.1)
    }

    /// A tool's text, or its error.
    async fn call(
        &self,
        session: &str,
        id: u64,
        tool: &str,
        arguments: Value,
    ) -> Result<String, ToolError> {
        let answer = self
            .request(
                session,
                id,
                "tools/call",
                json!({"name": tool, "arguments": arguments}),
            )
            .await?;
        let text: String = answer["result"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if answer["result"]["isError"] == true || answer.get("error").is_some() {
            let why = answer["error"]["message"]
                .as_str()
                .unwrap_or(&text)
                .to_owned();
            return Err(ToolError::new(
                "browser_error",
                why.chars().take(600).collect::<String>(),
            ));
        }
        Ok(text)
    }

    /// Ends a session: its context, cookies and storage go with it.
    async fn close(&self, session: &str) {
        self.client
            .delete(&self.endpoint)
            .header("Mcp-Session-Id", session)
            .send()
            .await
            .ok();
    }
}

fn runtime() -> Result<tokio::runtime::Handle, ToolError> {
    tokio::runtime::Handle::try_current().map_err(|_| unavailable("no runtime for the browser"))
}

/// A Playwright MCP server at `endpoint` (`http://playwright:8931/mcp`).
pub struct PlaywrightRenderer {
    mcp: McpHttp,
    max_chars: usize,
}

impl PlaywrightRenderer {
    /// A renderer that waits at most `timeout` for one page.
    pub fn new(endpoint: &str, timeout: Duration, max_chars: usize) -> Result<Self, String> {
        Ok(Self {
            mcp: McpHttp::new(endpoint, timeout)?,
            max_chars,
        })
    }

    async fn open(&self, url: &str) -> Result<Rendered, ToolError> {
        let session = self.mcp.open().await?;
        let done = async {
            self.mcp
                .call(&session, 2, "browser_navigate", json!({"url": url}))
                .await?;
            let shown = self
                .mcp
                .call(
                    &session,
                    3,
                    "browser_evaluate",
                    json!({"function": READ_PAGE}),
                )
                .await?;
            read_result(&shown, self.max_chars)
        }
        .await;
        self.mcp.close(&session).await;
        done
    }
}

impl PageRenderer for PlaywrightRenderer {
    fn render(&self, url: &str) -> Result<Rendered, ToolError> {
        check_url(url).map_err(|e| ToolError::new(e.code, e.message))?;
        let shown = runtime()?.block_on(self.open(url))?;
        // a page that sent the browser inside the network is not shown
        check_url(&shown.url).map_err(|e| ToolError::new(e.code, e.message))?;
        Ok(shown)
    }
}

/// The tools of Playwright MCP 0.0.85 (the pinned image) the browser members use, with an element named by
/// `target`: the schemas the server offers before any session is open.
const PINNED_TOOLS: [&str; 11] = [
    "browser_navigate",
    "browser_navigate_back",
    "browser_snapshot",
    "browser_click",
    "browser_hover",
    "browser_type",
    "browser_press_key",
    "browser_select_option",
    "browser_wait_for",
    "browser_tabs",
    "browser_evaluate",
];

struct Pinned;

impl RemoteTools for Pinned {
    fn schemas(&self) -> Vec<ToolSchema> {
        PINNED_TOOLS
            .iter()
            .map(|t| {
                function_schema(
                    &format!("mcp__{SERVER}__{t}"),
                    "",
                    json!({"type": "object", "properties": {"element": {"type": "string"}, "target": {"type": "string"}}}),
                )
            })
            .collect()
    }

    fn call(&mut self, _: &str, _: &Map<String, Value>) -> Result<Value, ToolError> {
        Err(unavailable("no session"))
    }
}

/// The `browser_*` schemas the server offers (T301).
pub fn browser_schemas() -> Vec<ToolSchema> {
    BrowserTools::wrap(Box::new(Pinned), SERVER)
        .map(|b| b.schemas())
        .unwrap_or_default()
}

/// The browser of one answer on the server (T301): one Playwright session, kept while the answer runs, so a click
/// acts on the page the model just read. Every address it is sent to must be public, allowed by the site's
/// robots.txt and outside the blocked domains; a page that leads inside the network is left for a blank one.
pub struct ServerBrowser {
    tools: BrowserTools,
    session: Arc<SessionGuard>,
}

struct SessionGuard {
    mcp: McpHttp,
    id: String,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        let (mcp, id) = (self.mcp.clone(), self.id.clone());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move { mcp.close(&id).await });
        }
    }
}

/// The session as the browser members see it: MCP tools `mcp__playwright__*`, with every address checked.
struct Remote {
    session: Arc<SessionGuard>,
    schemas: Vec<ToolSchema>,
    web: Arc<dyn WebTransport>,
    blocked_domains: Vec<String>,
    next_id: u64,
}

impl Remote {
    fn check(&self, url: &str) -> Result<(), ToolError> {
        check_url(url).map_err(|e| ToolError::new(e.code, e.message))?;
        if laris_tools::server_blocked(&self.blocked_domains, url) {
            return Err(ToolError::new(
                "domain_blocked",
                "this site is on the deployment's list of blocked domains",
            ));
        }
        self.web.allowed(url)
    }
}

/// The address a Playwright answer says the page is at (`- Page URL: ...`).
fn page_url(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("- Page URL:"))
        .map(str::trim)
}

impl RemoteTools for Remote {
    fn schemas(&self) -> Vec<ToolSchema> {
        self.schemas.clone()
    }

    fn call(&mut self, name: &str, arguments: &Map<String, Value>) -> Result<Value, ToolError> {
        let tool = name
            .strip_prefix(&format!("mcp__{SERVER}__"))
            .ok_or_else(|| ToolError::new("unknown_tool", name.to_owned()))?;
        if tool == "browser_navigate" {
            let url = arguments
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            self.check(url)?;
        }
        if tool == "browser_tabs"
            && let Some(url) = arguments.get("url").and_then(Value::as_str)
        {
            self.check(url)?;
        }
        self.next_id += 1;
        let (mcp, session, id) = (
            self.session.mcp.clone(),
            self.session.id.clone(),
            self.next_id,
        );
        let handle = runtime()?;
        let text =
            handle.block_on(mcp.call(&session, id, tool, Value::Object(arguments.clone())))?;
        // a click or a script may have led anywhere: the page must still be a public one
        if let Some(at) = page_url(&text)
            && at != "about:blank"
            && let Err(e) = self.check(at)
        {
            self.next_id += 1;
            let back = self.next_id;
            handle
                .block_on(mcp.call(
                    &session,
                    back,
                    "browser_navigate",
                    json!({"url": "about:blank"}),
                ))
                .ok();
            return Err(e);
        }
        Ok(json!({"content": text}))
    }
}

impl ServerBrowser {
    /// Opens a session on the Playwright server at `endpoint`.
    pub fn open(
        endpoint: &str,
        timeout: Duration,
        web: Arc<dyn WebTransport>,
        blocked_domains: Vec<String>,
    ) -> Result<Self, ToolError> {
        let mcp = McpHttp::new(endpoint, timeout).map_err(|e| unavailable(&e))?;
        let handle = runtime()?;
        let id = handle.block_on(mcp.open())?;
        let session = Arc::new(SessionGuard { mcp, id });
        let listed =
            handle.block_on(session.mcp.request(&session.id, 2, "tools/list", json!({})))?;
        let schemas: Vec<ToolSchema> = listed["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let name = t["name"].as_str()?;
                Some(function_schema(
                    &format!("mcp__{SERVER}__{name}"),
                    t["description"].as_str().unwrap_or_default(),
                    t["inputSchema"].clone(),
                ))
            })
            .collect();
        let remote = Remote {
            session: Arc::clone(&session),
            schemas,
            web,
            blocked_domains,
            next_id: 10,
        };
        let tools = BrowserTools::wrap(Box::new(remote), SERVER)
            .map_err(|_| unavailable("the browser offers none of the tools needed"))?;
        Ok(Self { tools, session })
    }

    /// Runs one `browser_*` member.
    pub fn call(&mut self, name: &str, arguments: &Map<String, Value>) -> Value {
        let _alive = &self.session;
        match self.tools.call(name, arguments) {
            Ok(v) => v,
            Err(e) => json!({"error": {"code": e.code, "message": e.message}}),
        }
    }
}

fn unavailable(why: &str) -> ToolError {
    ToolError::new(
        "render_unavailable",
        format!("the browser cannot be reached: {why}"),
    )
}

/// The JSON-RPC message of an answer: plain JSON, or the last `data:` line of an event stream.
fn message_of(text: &str) -> Value {
    if let Ok(v) = serde_json::from_str::<Value>(text.trim()) {
        return v;
    }
    text.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
        .next_back()
        .unwrap_or(Value::Null)
}

/// The page out of `browser_evaluate`'s answer: `### Result` then the value as JSON.
fn read_result(text: &str, max_chars: usize) -> Result<Rendered, ToolError> {
    let after = text
        .split_once("### Result")
        .map_or(text, |(_, rest)| rest)
        .trim_start();
    let json_text = after.split("\n###").next().unwrap_or(after).trim();
    let value: Value = serde_json::from_str(json_text)
        .map_err(|_| ToolError::new("render_failed", "the browser's answer could not be read"))?;
    let field = |k: &str| value[k].as_str().unwrap_or_default().to_owned();
    Ok(Rendered {
        url: field("url"),
        title: field("title"),
        text: field("text").chars().take(max_chars).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_stream_and_a_result_are_read() {
        let stream = "event: message\ndata: {\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"x\"}]},\"jsonrpc\":\"2.0\",\"id\":3}\n\n";
        assert_eq!(message_of(stream)["id"], 3);
        assert_eq!(message_of("{\"id\":4}")["id"], 4);
        let shown = read_result(
            "### Result\n{\"url\":\"https://a.org/x\",\"title\":\"T\",\"text\":\"Hello\\nworld\"}\n### Ran Playwright code\n```js\n```",
            5,
        )
        .unwrap();
        assert_eq!(
            (
                shown.url.as_str(),
                shown.title.as_str(),
                shown.text.as_str()
            ),
            ("https://a.org/x", "T", "Hello")
        );
        assert!(read_result("### Result\nnot json", 10).is_err());
    }

    #[test]
    fn an_inside_address_is_never_rendered() {
        let r =
            PlaywrightRenderer::new("http://127.0.0.1:1/mcp", Duration::from_secs(1), 100).unwrap();
        let e = r.render("http://10.0.0.1/").unwrap_err();
        assert_eq!(e.code, "refused_address");
    }
}
