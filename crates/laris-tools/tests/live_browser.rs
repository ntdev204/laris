//! The terminal's browser (T298, T299) against a real Playwright MCP server, started the way the client starts it:
//! inside the OS sandbox, `HOME` in its own folder. Run by hand only (it downloads the server and opens real pages):
//!   PLAYWRIGHT_BROWSERS_PATH=~/.cache/ms-playwright cargo test -p laris-tools --test live_browser -- --ignored --nocapture
#![allow(missing_docs)]
#![cfg(target_os = "linux")]

mod common;

use laris_sandbox::{Policy, Sandbox};
use laris_tools::{BrowserTools, McpLaunch, McpRemote, McpSpec, RemoteTools};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn helper() -> PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let ok = std::process::Command::new(cargo)
        .args([
            "build",
            "--offline",
            "-p",
            "laris-sandbox",
            "--bin",
            "laris-sandbox-helper",
        ])
        .status()
        .expect("cargo build")
        .success();
    assert!(ok, "the helper did not build");
    std::env::current_exe()
        .expect("exe")
        .ancestors()
        .map(|d| d.join("laris-sandbox-helper"))
        .find(|p| p.is_file())
        .expect("helper")
}

fn args(v: Value) -> serde_json::Map<String, Value> {
    v.as_object().expect("object").clone()
}

fn text_of(v: &Value) -> String {
    v.to_string()
}

#[test]
#[ignore = "starts Playwright MCP and opens real pages"]
fn the_terminal_browser_reads_and_clicks_a_real_page() {
    let home = common::temp_dir("live-browser").join("mcp");
    std::fs::create_dir_all(&home).unwrap();
    let sandbox = Sandbox::detect(
        Policy::workspace([home.clone()]).with_network(true),
        Some(helper()),
    )
    .expect("a sandbox on this machine");
    let browsers = std::env::var("PLAYWRIGHT_BROWSERS_PATH").expect("PLAYWRIGHT_BROWSERS_PATH");
    let spec = McpSpec {
        name: "playwright".into(),
        command: "npx".into(),
        args: [
            "-y",
            "@playwright/mcp@0.0.85",
            "--headless",
            "--browser=chromium",
            "--isolated",
            "--image-responses=omit",
        ]
        .map(str::to_owned)
        .to_vec(),
        env: vec![("PLAYWRIGHT_BROWSERS_PATH".into(), browsers)],
        start_timeout: Duration::from_secs(240),
        call_timeout: Duration::from_secs(90),
    };
    let (remote, statuses) = McpRemote::start(
        vec![Ok(spec)],
        &McpLaunch {
            sandbox: Some(Arc::new(sandbox)),
            home,
        },
    );
    println!("{statuses:?}");
    assert!(!remote.is_empty(), "the server did not start: {statuses:?}");
    let Ok(mut browser) = BrowserTools::wrap(Box::new(remote), "playwright") else {
        panic!("no browser tools");
    };
    let names: Vec<String> = browser
        .schemas()
        .into_iter()
        .map(|s| s.function.name)
        .collect();
    println!("offered: {names:?}");
    assert!(
        names.contains(&"browser_navigate".to_owned())
            && !names.iter().any(|n| n.starts_with("mcp__"))
    );

    let opened = browser
        .call("browser_navigate", &args(json!({"url": "example.com"})))
        .expect("navigate");
    println!(
        "navigate: {}",
        text_of(&opened).chars().take(300).collect::<String>()
    );
    let page = browser
        .call("browser_get_page_text", &args(json!({})))
        .expect("text");
    assert!(text_of(&page).contains("documentation"), "{page}");

    // the snapshot names the link; clicking it by its ref leaves the page
    let snapshot = text_of(
        &browser
            .call("browser_read_page", &args(json!({})))
            .expect("snapshot"),
    );
    let at = snapshot.find("link").expect("a link in the snapshot");
    let reference = snapshot[at..]
        .split("[ref=")
        .nth(1)
        .and_then(|r| r.split(']').next())
        .expect("a ref")
        .to_owned();
    println!("clicking {reference}");
    browser
        .call(
            "browser_left_click",
            &args(json!({"target": {"type": "ref", "ref": reference}})),
        )
        .expect("click");
    let after = text_of(
        &browser
            .call("browser_get_page_text", &args(json!({})))
            .expect("text"),
    );
    println!(
        "after click: {}",
        after.chars().take(200).collect::<String>()
    );
    assert!(
        !after.contains("This domain is for use in documentation"),
        "the click left the page"
    );
    let back = browser
        .call("browser_navigate", &args(json!({"url": "back"})))
        .expect("back");
    assert!(text_of(&back).contains("example.com"), "{back}");
}
