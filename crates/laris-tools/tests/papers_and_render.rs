//! T299: `paper_search` through Semantic Scholar (its key sent as a header, a busy answer waited out, OpenAlex when
//! the key is refused) and `web_fetch` through a browser for a page built by scripts, over scripted transports.
#![allow(missing_docs)]

mod common;

use common::temp_dir;
use laris_config::Settings;
use laris_config::settings::PaperSource;
use laris_tools::{Context, Page, PageRenderer, Registry, Rendered, ToolError, WebTransport};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn leak(value: Value) -> &'static serde_json::Map<String, Value> {
    Box::leak(Box::new(value.as_object().expect("an object").clone()))
}

type Reply = Box<dyn Fn(&str, usize) -> (u16, String, String) + Send + Sync>;

/// A request as sent: its address and headers.
type Sent = (String, Vec<(String, String)>);

/// Records each request with its headers; answers (status, content type, body) by address and attempt.
struct Keyed {
    seen: Mutex<Vec<Sent>>,
    reply: Reply,
}

impl WebTransport for Keyed {
    fn get(&self, url: &str, accept: &str) -> Result<Page, ToolError> {
        self.get_with(url, accept, &[])
    }

    fn get_with(
        &self,
        url: &str,
        _accept: &str,
        headers: &[(String, String)],
    ) -> Result<Page, ToolError> {
        let mut seen = self.seen.lock().expect("lock");
        let attempt = seen.iter().filter(|(u, _)| u == url).count();
        seen.push((url.to_owned(), headers.to_vec()));
        let (status, kind, body) = (self.reply)(url, attempt);
        Ok(Page {
            status,
            url: url.to_owned(),
            content_type: kind,
            body: body.into_bytes(),
            truncated: false,
        })
    }
}

fn keyed(
    reply: impl Fn(&str, usize) -> (u16, String, String) + Send + Sync + 'static,
) -> Arc<Keyed> {
    Arc::new(Keyed {
        seen: Mutex::new(Vec::new()),
        reply: Box::new(reply),
    })
}

fn registry(
    name: &str,
    web: Arc<Keyed>,
    key: Option<&str>,
    renderer: Option<Arc<dyn PageRenderer>>,
) -> Registry {
    let project = temp_dir(name).join("project");
    std::fs::create_dir_all(&project).expect("project");
    let mut settings = Settings::default();
    settings.web.semantic_scholar_url = "https://scholar.example.org/graph/v1/paper/search".into();
    settings.web.paper_search_url = "https://works.example.org/works".into();
    settings.web.paper_source = PaperSource::Auto;
    let mut ctx = Context::new(&project, &settings)
        .expect("context")
        .with_web(web);
    if let Some(key) = key {
        ctx = ctx.with_paper_key(key.to_owned());
    }
    if let Some(r) = renderer {
        ctx = ctx.with_renderer(r);
    }
    Registry::server_web(ctx)
}

const SCHOLAR: &str = r#"{"total": 2, "data": [
 {"paperId": "p1", "title": "Learning  MPC", "year": 2023, "authors": [{"name": "A. One"}, {"name": "B. Two"}],
  "externalIds": {"DOI": "10.1/x", "ArXiv": "2301.00001"}, "openAccessPdf": {"url": "https://pub.example/x.pdf"},
  "abstract": "We learn a controller.", "url": "https://www.semanticscholar.org/paper/p1", "venue": "CDC",
  "citationCount": 7},
 {"paperId": "p2", "title": "No archive", "year": 2021, "authors": [], "externalIds": {},
  "openAccessPdf": null, "abstract": null, "url": "https://www.semanticscholar.org/paper/p2"}]}"#;

const WORKS: &str = r#"{"meta": {"count": 1}, "results": [{"id": "https://openalex.org/W1", "title": "From the works index",
 "publication_year": 2020, "authorships": [], "doi": "https://doi.org/10.2/y", "locations": []}]}"#;

fn json_reply(status: u16, body: &str) -> (u16, String, String) {
    (status, "application/json".into(), body.into())
}

#[test]
fn semantic_scholar_answers_with_the_key_in_a_header_and_arxiv_first() {
    let web = keyed(|_, _| json_reply(200, SCHOLAR));
    let mut r = registry("s2-ok", Arc::clone(&web), Some("k-123"), None);
    let out = r.call(
        "paper_search",
        leak(json!({"query": "learning mpc", "from_year": 2020})),
    );
    assert_eq!(out["source"], "semantic_scholar", "{out}");
    let first = &out["results"][0];
    assert_eq!(first["title"], "Learning MPC");
    assert_eq!(first["pdf_url"], "https://arxiv.org/pdf/2301.00001");
    assert_eq!(
        first["other_pdf_urls"],
        json!(["https://pub.example/x.pdf"])
    );
    assert_eq!(first["doi"], "https://doi.org/10.1/x");
    assert_eq!(first["citations"], 7);
    assert_eq!(out["results"][1]["pdf_url"], "");
    let seen = web.seen.lock().unwrap();
    let (url, headers) = &seen[0];
    assert!(url.starts_with("https://scholar.example.org/") && url.contains("query=learning+mpc"));
    assert!(
        url.contains("&openAccessPdf") && url.contains("&year=2020-"),
        "{url}"
    );
    assert_eq!(headers, &[("x-api-key".to_owned(), "k-123".to_owned())]);
    // the key is in no result
    assert!(!out.to_string().contains("k-123"));
}

#[test]
fn a_busy_answer_is_waited_out() {
    let web = keyed(|_, attempt| {
        if attempt == 0 {
            json_reply(429, "{}")
        } else {
            json_reply(200, SCHOLAR)
        }
    });
    let mut r = registry("s2-busy", Arc::clone(&web), Some("k"), None);
    let out = r.call("paper_search", leak(json!({"query": "mpc"})));
    assert_eq!(out["source"], "semantic_scholar", "{out}");
    assert_eq!(web.seen.lock().unwrap().len(), 2);
}

#[test]
fn a_refused_key_falls_back_to_openalex_and_says_so() {
    let web = keyed(|url, _| {
        if url.contains("scholar.example.org") {
            json_reply(403, r#"{"message": "Forbidden"}"#)
        } else {
            json_reply(200, WORKS)
        }
    });
    let mut r = registry("s2-refused", Arc::clone(&web), Some("bad"), None);
    let out = r.call("paper_search", leak(json!({"query": "mpc"})));
    assert_eq!(out["source"], "openalex", "{out}");
    assert!(out["note"].as_str().unwrap().contains("paper_key_rejected"));
    assert_eq!(out["results"][0]["title"], "From the works index");
    // OpenAlex never gets the key
    let seen = web.seen.lock().unwrap();
    assert!(
        seen.iter()
            .filter(|(u, _)| u.contains("works.example.org"))
            .all(|(_, h)| h.is_empty())
    );
}

#[test]
fn without_a_key_openalex_answers() {
    let web = keyed(|_, _| json_reply(200, WORKS));
    let mut r = registry("s2-nokey", Arc::clone(&web), None, None);
    let out = r.call("paper_search", leak(json!({"query": "mpc"})));
    assert_eq!(out["source"], "openalex");
    assert!(
        web.seen
            .lock()
            .unwrap()
            .iter()
            .all(|(u, _)| u.contains("works.example.org"))
    );
}

struct Browser {
    opened: Mutex<Vec<String>>,
    lands_on: String,
}

impl PageRenderer for Browser {
    fn render(&self, url: &str) -> Result<Rendered, ToolError> {
        self.opened.lock().unwrap().push(url.to_owned());
        Ok(Rendered {
            url: self.lands_on.clone(),
            title: "Rendered".into(),
            text: "The article text that scripts put on the page. ".repeat(20),
        })
    }
}

const EMPTY_APP: &str = r#"<html><head><title>App</title></head><body><div id="root"></div><script src="app.js"></script></body></html>"#;

#[test]
fn a_page_built_by_scripts_is_read_through_the_browser() {
    let web = keyed(|_, _| (200, "text/html".into(), EMPTY_APP.into()));
    let browser = Arc::new(Browser {
        opened: Mutex::new(Vec::new()),
        lands_on: "https://app.example.org/a".into(),
    });
    let mut r = registry(
        "render",
        web,
        None,
        Some(Arc::clone(&browser) as Arc<dyn PageRenderer>),
    );
    let out = r.call(
        "web_fetch",
        leak(json!({"url": "https://app.example.org/a"})),
    );
    assert_eq!(out["read_by"], "browser", "{out}");
    assert!(
        out["content"]
            .as_str()
            .unwrap()
            .contains("scripts put on the page")
    );
    assert_eq!(browser.opened.lock().unwrap().len(), 1);
}

#[test]
fn a_page_with_text_or_a_refusal_never_reaches_the_browser() {
    let full = format!(
        "<html><body><p>{}</p></body></html>",
        "Plenty of text here. ".repeat(40)
    );
    for (status, body) in [(200, full), (403, EMPTY_APP.to_owned())] {
        let web = keyed(move |_, _| (status, "text/html".into(), body.clone()));
        let browser = Arc::new(Browser {
            opened: Mutex::new(Vec::new()),
            lands_on: "https://a.org/".into(),
        });
        let mut r = registry(
            "no-render",
            web,
            None,
            Some(Arc::clone(&browser) as Arc<dyn PageRenderer>),
        );
        let out = r.call("web_fetch", leak(json!({"url": "https://a.org/x"})));
        assert!(browser.opened.lock().unwrap().is_empty(), "{status}: {out}");
    }
}
