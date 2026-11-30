//! A browser for pages built by scripts (T299): `web_fetch` asks a Playwright MCP server over HTTP (streamable HTTP
//! transport, one session per page) when a page's HTML holds almost no text. The browser runs in its own container
//! with its own honest `User-Agent`; the server checks every address it is given and every address it lands on.

use laris_model_client::check_url;
use laris_tools::{PageRenderer, Rendered, ToolError};
use serde_json::{Value, json};
use std::time::Duration;

/// What the page shows, read in the page itself.
const READ_PAGE: &str = "() => ({url: location.href, title: document.title, text: document.body ? document.body.innerText : ''})";

/// A Playwright MCP server at `endpoint` (`http://playwright:8931/mcp`).
pub struct PlaywrightRenderer {
    endpoint: String,
    client: reqwest::Client,
    max_chars: usize,
}

impl PlaywrightRenderer {
    /// A renderer that waits at most `timeout` for one page.
    pub fn new(endpoint: &str, timeout: Duration, max_chars: usize) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("renderer: {e}"))?;
        Ok(Self {
            endpoint: endpoint.trim().to_owned(),
            client,
            max_chars,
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

    async fn call(
        &self,
        session: &str,
        id: u64,
        tool: &str,
        arguments: Value,
    ) -> Result<String, ToolError> {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                          "params": {"name": tool, "arguments": arguments}});
        let (_, answer) = self.send(Some(session), &body).await?;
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
                "render_failed",
                why.chars().take(300).collect::<String>(),
            ));
        }
        Ok(text)
    }

    async fn open(&self, url: &str) -> Result<Rendered, ToolError> {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "laris-server", "version": env!("CARGO_PKG_VERSION")}}});
        let (session, _) = self.send(None, &hello).await?;
        let session = session.ok_or_else(|| unavailable("the browser gave no session"))?;
        let done = async {
            self.send(
                Some(&session),
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            )
            .await
            .ok();
            self.call(&session, 2, "browser_navigate", json!({"url": url}))
                .await?;
            let shown = self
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
        // the session ends with the page: its context, cookies and storage go with it
        self.client
            .delete(&self.endpoint)
            .header("Mcp-Session-Id", &session)
            .send()
            .await
            .ok();
        done
    }
}

impl PageRenderer for PlaywrightRenderer {
    fn render(&self, url: &str) -> Result<Rendered, ToolError> {
        check_url(url).map_err(|e| ToolError::new(e.code, e.message))?;
        let handle = tokio::runtime::Handle::try_current()
            .map_err(|_| unavailable("no runtime for the browser"))?;
        let shown = handle.block_on(self.open(url))?;
        // a page that sent the browser inside the network is not shown
        check_url(&shown.url).map_err(|e| ToolError::new(e.code, e.message))?;
        Ok(shown)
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
