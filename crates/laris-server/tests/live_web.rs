//! Live checks of T299 against the real services, run by hand only:
//!   LARIS_LIVE_S2_KEY=... LARIS_LIVE_RENDER_URL=http://127.0.0.1:18931/mcp \
//!     cargo test -p laris-server --test live_web -- --ignored --nocapture
#![allow(missing_docs)]

use laris_server::policy::render::PlaywrightRenderer;
use laris_server::policy::server_tools::{Secret, ServerToolSettings, ServerTools};
use laris_tools::PageRenderer;
use serde_json::Value;
use std::time::Duration;

fn tools() -> ServerTools {
    let mut s = ServerToolSettings {
        enabled: true,
        ..ServerToolSettings::default()
    };
    s.web.contact = "https://github.com/laris-project".into();
    s.paper_key = std::env::var("LARIS_LIVE_S2_KEY").ok().map(Secret);
    s.web.render_url = std::env::var("LARIS_LIVE_RENDER_URL").unwrap_or_default();
    ServerTools::new(s).expect("tools").expect("on")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "reaches Semantic Scholar"]
async fn semantic_scholar_finds_papers_with_the_key() {
    let t = tools();
    let o = t
        .call(
            "paper_search",
            r#"{"query": "model predictive control reinforcement learning", "max_results": 3}"#,
            "live",
        )
        .await;
    println!("{}", o.text.chars().take(1500).collect::<String>());
    let v: Value = o.record.clone();
    println!("record: {v}");
    assert!(o.text.contains("semantic_scholar"), "{}", o.text);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a Playwright MCP server"]
async fn the_browser_renders_a_page() {
    let url = std::env::var("LARIS_LIVE_RENDER_URL").expect("LARIS_LIVE_RENDER_URL");
    let r = PlaywrightRenderer::new(&url, Duration::from_secs(60), 5_000).unwrap();
    let shown = tokio::task::spawn_blocking(move || r.render("https://example.com/"))
        .await
        .unwrap()
        .expect("rendered");
    println!("{shown:?}");
    assert!(shown.text.contains("documentation"));
    assert!(shown.url.starts_with("https://example.com"));
}
