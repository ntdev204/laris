//! Every client tool and the server's web tools, run for real: files, search, commands, memory, and the web over the
//! real network through the polite transport (T271, T298). It needs the internet, so it is ignored by default:
//! `cargo test -p laris-cli --test live_tools -- --ignored --nocapture`.
#![allow(missing_docs)]

use laris_cli::headless::web::WebBridge;
use laris_config::Settings;
use laris_tools::{Context, Polite, PoliteSettings, Registry, WebTransport};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laris-live-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.canonicalize().expect("canonical")
}

fn registries(base: &std::path::Path) -> (Registry, Registry) {
    let project = base.join("project");
    std::fs::create_dir_all(&project).expect("project");
    let settings = Settings::default();
    let web = &settings.web;
    let runtime = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let client = laris_model_client::WebClient::new(laris_model_client::WebOptions {
        timeout: std::time::Duration::from_secs(web.timeout_seconds),
        max_bytes: usize::try_from(web.max_bytes).unwrap_or(usize::MAX),
        max_redirects: web.max_redirects,
        user_agent: web.agent(),
        trusted_hosts: Vec::new(),
    })
    .expect("web client");
    let ctx = Context::new(&project, &settings)
        .expect("context")
        .with_checkpoints(base.join("checkpoints"))
        .with_memory_dir(base.join("memory"))
        .with_skill_dirs(vec![base.join("skills")]);
    let polite: Arc<dyn WebTransport> = Arc::new(Polite::new(
        Arc::new(WebBridge { client, runtime }),
        PoliteSettings {
            respect_robots: web.respect_robots,
            robots_agent: web.robots_agent.clone(),
            host_interval: std::time::Duration::from_millis(web.host_interval_ms),
            cache_ttl: std::time::Duration::from_secs(web.cache_seconds),
            cache_entries: web.cache_entries as usize,
        },
    ));
    let server = Context::new(&project, &settings)
        .expect("context")
        .with_web(polite);
    (Registry::client(ctx), Registry::server_web(server))
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().expect("an object").clone()
}

#[test]
#[ignore = "uses the network"]
fn every_tool_works() {
    let base = temp("all");
    std::fs::create_dir_all(base.join("skills/greet")).expect("skill dir");
    std::fs::write(
        base.join("skills/greet/SKILL.md"),
        "---\nname: greet\ndescription: Say hello\n---\nSay hello politely.\n",
    )
    .expect("skill");
    let (mut client, mut server) = registries(&base);
    let client_names: Vec<String> = client
        .schemas()
        .iter()
        .map(|s| s.function.name.clone())
        .collect();
    let server_names: Vec<String> = server
        .schemas()
        .iter()
        .map(|s| s.function.name.clone())
        .collect();
    let names: Vec<String> = client_names.iter().chain(&server_names).cloned().collect();
    println!("tools: {names:?}");
    let calls: Vec<(&str, Value)> = vec![
        ("now", json!({})),
        (
            "str_replace_based_edit_tool",
            json!({"command": "create", "path": "notes/a.md", "file_text": "alpha beta\ngamma\n"}),
        ),
        (
            "str_replace_based_edit_tool",
            json!({"command": "view", "path": "notes/a.md"}),
        ),
        (
            "str_replace_based_edit_tool",
            json!({"command": "str_replace", "path": "notes/a.md", "old_str": "gamma", "new_str": "delta"}),
        ),
        ("glob", json!({"pattern": "**/*.md"})),
        ("grep", json!({"pattern": "delta"})),
        ("bash", json!({"command": "echo hello"})),
        (
            "memory",
            json!({"command": "create", "path": "/memories/answers.md", "file_text": "The owner prefers short answers.\n"}),
        ),
        ("use_skill", json!({"name": "greet"})),
        (
            "web_search",
            json!({"query": "nonlinear model predictive control embedded"}),
        ),
        ("web_search", json!({"query": "điều khiển dự báo mô hình"})),
        (
            "paper_search",
            json!({"query": "nonlinear model predictive control microcontroller"}),
        ),
        (
            "web_fetch",
            json!({"url": "https://arxiv.org/abs/2507.21259"}),
        ),
        (
            "web_fetch",
            json!({"url": "https://doi.org/10.3390/electronics14142775"}),
        ),
        (
            "web_fetch",
            json!({"url": "https://en.wikipedia.org/wiki/Model_predictive_control"}),
        ),
    ];
    let mut failed = Vec::new();
    for (name, arguments) in calls {
        if !names.iter().any(|n| n == name) {
            failed.push(format!("{name}: not offered"));
            continue;
        }
        let tools = if client_names.iter().any(|n| n == name) {
            &mut client
        } else {
            &mut server
        };
        let result = tools.call(name, &args(arguments.clone()));
        let shown: String = result.to_string().chars().take(300).collect();
        println!("{name}({arguments}) -> {shown}");
        if result.get("error").is_some() {
            failed.push(format!("{name}: {}", result["error"]));
        }
    }
    assert!(
        failed.is_empty(),
        "tools that failed:\n{}",
        failed.join("\n")
    );
}
