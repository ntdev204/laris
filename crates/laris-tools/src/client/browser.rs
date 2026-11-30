//! The browser toolset, after Claude's browser use tool (`browser_toolset_20260801`): navigate, read and act on web
//! pages in a real browser on the user's machine. LARIS has no browser driver of its own; the members are carried
//! out by a browser MCP server the user configures (`mcp.browser` names it, for example Playwright MCP), whose own
//! tools are then hidden behind these names.
//!
//! The members are Claude's text members, prefixed `browser_` because a function list has no toolset name:
//! `browser_navigate`, `browser_read_page`, `browser_get_page_text`, `browser_left_click`, `browser_right_click`,
//! `browser_double_click`, `browser_hover`, `browser_scroll_to`, `browser_type`, `browser_key`, `browser_form_input`,
//! `browser_wait`, `browser_new_tab`, `browser_list_tabs`, `browser_switch_tab` and `browser_close_tab`. The image
//! members (`screenshot`, `zoom`) and pointer coordinates are left out: the model reads text, and an element is
//! named by the reference `browser_read_page` gave it. A member the server cannot carry out is not offered.
//!
//! Every page is third-party content: the registry marks the results untrusted, and the members are asked about
//! like any remote tool.

use crate::error::ToolError;
use crate::names::BROWSER_PREFIX;
use crate::registry::{RemoteTools, function_schema};
use laris_protocol::ToolSchema;
use serde_json::{Map, Value, json};

type Args = Map<String, Value>;

/// The toolset over the tools of `inner`, the browser server's tools taken from it.
pub struct BrowserTools {
    inner: Box<dyn RemoteTools>,
    /// `mcp__<server>__` of the browser server.
    prefix: String,
    /// The server's tools by their own name (`browser_click`, ...).
    targets: Vec<String>,
    /// Whether the server names an element by `target` (Playwright MCP from 0.0.85) instead of `ref`.
    by_target: bool,
    /// The element last clicked: where `browser_type` types.
    focus: Option<String>,
}

/// A member: its name after the prefix, its description and parameters, and the server tools it needs (any one).
struct Member {
    name: &'static str,
    description: &'static str,
    parameters: Value,
    needs: &'static [&'static str],
}

fn ref_target() -> Value {
    json!({"type": "object", "description": "The element: {\"type\": \"ref\", \"ref\": \"<ref from browser_read_page>\"}",
           "properties": {"type": {"type": "string", "enum": ["ref"]}, "ref": {"type": "string"}},
           "required": ["ref"]})
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn members() -> Vec<Member> {
    let tab = json!({"type": "integer", "description": "Tab number from browser_list_tabs"});
    let click = |name, description| Member {
        name,
        description,
        parameters: object(
            json!({"target": ref_target(), "modifiers": {"type": "string"}}),
            &["target"],
        ),
        needs: &["browser_click"],
    };
    vec![
        Member {
            name: "navigate",
            description: "Load an http or https address in the current tab (no scheme means https), or `back` to go \
                          back in its history.",
            parameters: object(json!({"url": {"type": "string"}}), &["url"]),
            needs: &["browser_navigate"],
        },
        Member {
            name: "read_page",
            description: "The page's accessibility tree as text, each element tagged with a reference such as `e12` \
                          to name it in the other members.",
            parameters: object(
                json!({"filter": {"type": "string", "enum": ["interactive", "all"]}}),
                &[],
            ),
            needs: &["browser_snapshot"],
        },
        Member {
            name: "get_page_text",
            description: "The page's visible text, for articles and documentation.",
            parameters: object(json!({}), &[]),
            needs: &["browser_evaluate", "browser_snapshot"],
        },
        click("left_click", "Left-click an element."),
        click("right_click", "Right-click an element."),
        click("double_click", "Double-click an element."),
        Member {
            name: "hover",
            description: "Move the pointer over an element.",
            parameters: object(json!({"target": ref_target()}), &["target"]),
            needs: &["browser_hover"],
        },
        Member {
            name: "scroll_to",
            description: "Scroll an element into view.",
            parameters: object(json!({"target": ref_target()}), &["target"]),
            needs: &["browser_hover"],
        },
        Member {
            name: "type",
            description: "Type text into the element last clicked.",
            parameters: object(json!({"text": {"type": "string"}}), &["text"]),
            needs: &["browser_type"],
        },
        Member {
            name: "key",
            description: "Press a key or a chord (`Enter`, `ctrl+a`), or a space-separated sequence; repeat 1 to 100.",
            parameters: object(
                json!({"text": {"type": "string"}, "repeat": {"type": "integer", "minimum": 1, "maximum": 100}}),
                &["text"],
            ),
            needs: &["browser_press_key"],
        },
        Member {
            name: "form_input",
            description: "Set a form element: text for a field, an option's text for a list, true or false for a \
                          checkbox (which clicks it).",
            parameters: object(
                json!({"target": ref_target(), "value": {}}),
                &["target", "value"],
            ),
            needs: &["browser_type"],
        },
        Member {
            name: "wait",
            description: "Wait `duration` seconds, 0 to 30.",
            parameters: object(
                json!({"duration": {"type": "number", "minimum": 0, "maximum": 30}}),
                &["duration"],
            ),
            needs: &["browser_wait_for"],
        },
        Member {
            name: "new_tab",
            description: "Open a tab and make it the current one.",
            parameters: object(json!({}), &[]),
            needs: &["browser_tabs", "browser_tab_new"],
        },
        Member {
            name: "list_tabs",
            description: "The open tabs.",
            parameters: object(json!({}), &[]),
            needs: &["browser_tabs", "browser_tab_list"],
        },
        Member {
            name: "switch_tab",
            description: "Make tab `tab_id` the current one.",
            parameters: object(json!({"tab_id": tab.clone()}), &["tab_id"]),
            needs: &["browser_tabs", "browser_tab_select"],
        },
        Member {
            name: "close_tab",
            description: "Close tab `tab_id`.",
            parameters: object(json!({"tab_id": tab}), &["tab_id"]),
            needs: &["browser_tabs", "browser_tab_close"],
        },
    ]
}

/// `ctrl+shift+a` as the browser server names keys (`Control+Shift+a`).
fn key_name(chord: &str) -> String {
    chord
        .split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Control".to_owned(),
            "shift" => "Shift".to_owned(),
            "alt" | "option" => "Alt".to_owned(),
            "cmd" | "meta" | "super" | "win" => "Meta".to_owned(),
            "enter" | "return" => "Enter".to_owned(),
            "esc" | "escape" => "Escape".to_owned(),
            "tab" => "Tab".to_owned(),
            "backspace" => "Backspace".to_owned(),
            "space" => " ".to_owned(),
            _ => part.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn modifiers(chord: &str) -> Vec<String> {
    chord
        .split('+')
        .filter(|p| !p.trim().is_empty())
        .map(key_name)
        .collect()
}

fn the_ref(args: &Args) -> Result<String, ToolError> {
    args.get("target")
        .and_then(|t| t.get("ref"))
        .and_then(Value::as_str)
        .filter(|r| !r.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            ToolError::new(
                "invalid_arguments",
                "target must be {\"type\": \"ref\", \"ref\": \"...\"} with a reference from browser_read_page",
            )
        })
}

fn text_of(args: &Args, key: &str) -> Result<String, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ToolError::new("invalid_arguments", format!("missing argument `{key}`")))
}

impl BrowserTools {
    /// The toolset over the server whose tools are `mcp__<server>__*` in `inner`; `inner` back, unchanged, when that
    /// server offers no tool a member needs.
    pub fn wrap(inner: Box<dyn RemoteTools>, server: &str) -> Result<Self, Box<dyn RemoteTools>> {
        let prefix = format!("mcp__{}__", crate::mcp::clean(server));
        let targets: Vec<String> = inner
            .schemas()
            .iter()
            .filter_map(|s| s.function.name.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        let by_target = inner.schemas().iter().any(|s| {
            s.function.name == format!("{prefix}browser_click")
                && s.function
                    .parameters
                    .as_ref()
                    .is_some_and(|p| p["properties"].get("target").is_some())
        });
        let wrapped = Self {
            inner,
            prefix,
            targets,
            by_target,
            focus: None,
        };
        if wrapped.offered().next().is_none() {
            return Err(wrapped.inner);
        }
        Ok(wrapped)
    }

    fn has(&self, target: &str) -> bool {
        self.targets.iter().any(|t| t == target)
    }

    fn offered(&self) -> impl Iterator<Item = Member> + '_ {
        members()
            .into_iter()
            .filter(|m| m.needs.iter().any(|n| self.has(n)))
    }

    /// The arguments naming an element, in the form the server takes, with `extra` added.
    fn element(&self, element: impl Into<String>, reference: &str, extra: Value) -> Value {
        let mut out = extra;
        let key = if self.by_target { "target" } else { "ref" };
        out["element"] = json!(element.into());
        out[key] = json!(reference);
        out
    }

    fn send(&mut self, target: &str, arguments: Value) -> Result<Value, ToolError> {
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        self.inner
            .call(&format!("{}{target}", self.prefix), &arguments)
    }

    fn tabs(
        &mut self,
        action: &str,
        legacy: &str,
        tab: Option<&Value>,
    ) -> Result<Value, ToolError> {
        if self.has("browser_tabs") {
            let mut arguments = json!({"action": action});
            if let Some(index) = tab {
                arguments["index"] = index.clone();
            }
            return self.send("browser_tabs", arguments);
        }
        let arguments = tab.map_or_else(|| json!({}), |index| json!({"index": index}));
        self.send(legacy, arguments)
    }

    fn member(&mut self, member: &str, args: &Args) -> Result<Value, ToolError> {
        match member {
            "navigate" => {
                let url = text_of(args, "url")?;
                let url = url.trim();
                if url.eq_ignore_ascii_case("back") {
                    return self.send("browser_navigate_back", json!({}));
                }
                if url.eq_ignore_ascii_case("forward") || url.eq_ignore_ascii_case("reload") {
                    return Err(ToolError::new(
                        "unsupported",
                        "this browser goes back only; navigate to the address again to reload",
                    ));
                }
                let url = if url.contains("://") {
                    url.to_owned()
                } else {
                    format!("https://{url}")
                };
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(ToolError::new(
                        "invalid_arguments",
                        "only http and https addresses are opened",
                    ));
                }
                self.focus = None;
                self.send("browser_navigate", json!({"url": url}))
            }
            "read_page" => self.send("browser_snapshot", json!({})),
            "get_page_text" if self.has("browser_evaluate") => self.send(
                "browser_evaluate",
                json!({"function": "() => document.body ? document.body.innerText : ''"}),
            ),
            "get_page_text" => self.send("browser_snapshot", json!({})),
            "left_click" | "right_click" | "double_click" => {
                let reference = the_ref(args)?;
                let mut arguments =
                    self.element(format!("element {reference}"), &reference, json!({}));
                if member == "right_click" {
                    arguments["button"] = json!("right");
                }
                if member == "double_click" {
                    arguments["doubleClick"] = json!(true);
                }
                if let Some(chord) = args.get("modifiers").and_then(Value::as_str) {
                    arguments["modifiers"] = json!(modifiers(chord));
                }
                let out = self.send("browser_click", arguments)?;
                self.focus = Some(reference);
                Ok(out)
            }
            "hover" | "scroll_to" => {
                let reference = the_ref(args)?;
                self.send(
                    "browser_hover",
                    self.element(format!("element {reference}"), &reference, json!({})),
                )
            }
            "type" => {
                let text = text_of(args, "text")?;
                let reference = self.focus.clone().ok_or_else(|| {
                    ToolError::new(
                        "no_focus",
                        "click the field first (browser_left_click), or use browser_form_input with its reference",
                    )
                })?;
                self.send(
                    "browser_type",
                    self.element(
                        format!("element {reference}"),
                        &reference,
                        json!({"text": text}),
                    ),
                )
            }
            "key" => {
                let text = text_of(args, "text")?;
                let repeat = args
                    .get("repeat")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 100);
                let mut last = json!({"content": ""});
                for _ in 0..repeat {
                    for chord in text.split_whitespace() {
                        last = self.send("browser_press_key", json!({"key": key_name(chord)}))?;
                    }
                }
                Ok(last)
            }
            "form_input" => {
                let reference = the_ref(args)?;
                let element = format!("element {reference}");
                match args.get("value") {
                    Some(Value::Bool(_)) => self.send(
                        "browser_click",
                        self.element(element.clone(), &reference, json!({})),
                    ),
                    Some(value) => {
                        let text = value
                            .as_str()
                            .map_or_else(|| value.to_string(), str::to_owned);
                        if self.has("browser_select_option") {
                            // a list takes the option; a field refuses it, and is typed into instead
                            let chosen = self.send(
                                "browser_select_option",
                                self.element(
                                    element.clone(),
                                    &reference,
                                    json!({"values": [text]}),
                                ),
                            );
                            if chosen.is_ok() {
                                return chosen;
                            }
                        }
                        self.send(
                            "browser_type",
                            self.element(element.clone(), &reference, json!({"text": text})),
                        )
                    }
                    None => Err(ToolError::new(
                        "invalid_arguments",
                        "missing argument `value`",
                    )),
                }
            }
            "wait" => {
                let seconds = args
                    .get("duration")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.0, 30.0);
                self.send("browser_wait_for", json!({"time": seconds}))
            }
            "new_tab" => self.tabs("new", "browser_tab_new", None),
            "list_tabs" => self.tabs("list", "browser_tab_list", None),
            "switch_tab" => self.tabs("select", "browser_tab_select", args.get("tab_id")),
            "close_tab" => self.tabs("close", "browser_tab_close", args.get("tab_id")),
            other => Err(ToolError::new(
                "unknown_tool",
                format!("unknown browser member: {other}"),
            )),
        }
    }
}

impl RemoteTools for BrowserTools {
    fn schemas(&self) -> Vec<ToolSchema> {
        let mut out: Vec<ToolSchema> = self
            .inner
            .schemas()
            .into_iter()
            .filter(|s| !s.function.name.starts_with(&self.prefix))
            .collect();
        out.extend(self.offered().map(|m| {
            function_schema(
                &format!("{BROWSER_PREFIX}{}", m.name),
                m.description,
                m.parameters,
            )
        }));
        out
    }

    fn call(&mut self, name: &str, arguments: &Args) -> Result<Value, ToolError> {
        if let Some(member) = name.strip_prefix(BROWSER_PREFIX)
            && self.offered().any(|m| m.name == member)
        {
            return self.member(member, arguments);
        }
        if name.starts_with(&self.prefix) {
            return Err(ToolError::new(
                "unknown_tool",
                format!("unknown tool: {name}"),
            ));
        }
        self.inner.call(name, arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser server that records what it was asked.
    struct Fake {
        tools: Vec<&'static str>,
        asked: std::sync::Arc<std::sync::Mutex<Vec<(String, Value)>>>,
    }

    impl RemoteTools for Fake {
        fn schemas(&self) -> Vec<ToolSchema> {
            self.tools
                .iter()
                .map(|t| function_schema(t, "x", json!({"type": "object"})))
                .collect()
        }
        fn call(&mut self, name: &str, arguments: &Args) -> Result<Value, ToolError> {
            self.asked
                .lock()
                .unwrap()
                .push((name.to_owned(), Value::Object(arguments.clone())));
            Ok(json!({"content": "ok"}))
        }
    }

    fn args(v: Value) -> Args {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn members_map_onto_the_server_and_its_own_tools_are_hidden() {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let fake = Fake {
            tools: vec![
                "mcp__pw__browser_navigate",
                "mcp__pw__browser_snapshot",
                "mcp__pw__browser_click",
                "mcp__pw__browser_type",
                "mcp__pw__browser_press_key",
                "mcp__other__lookup",
            ],
            asked: std::sync::Arc::clone(&asked),
        };
        let Ok(mut browser) = BrowserTools::wrap(Box::new(fake), "pw") else {
            panic!("the browser server has tools");
        };
        let names: Vec<String> = browser
            .schemas()
            .iter()
            .map(|s| s.function.name.clone())
            .collect();
        assert!(names.contains(&"browser_navigate".to_owned()));
        assert!(names.contains(&"mcp__other__lookup".to_owned()));
        assert!(!names.iter().any(|n| n.starts_with("mcp__pw__")));
        assert!(
            !names.contains(&"browser_list_tabs".to_owned()),
            "no tab tool on this server"
        );

        browser
            .call("browser_navigate", &args(json!({"url": "example.org"})))
            .unwrap();
        assert_eq!(
            browser
                .call("browser_type", &args(json!({"text": "x"})))
                .unwrap_err()
                .code,
            "no_focus"
        );
        browser
            .call(
                "browser_left_click",
                &args(json!({"target": {"type": "ref", "ref": "e3"}, "modifiers": "ctrl"})),
            )
            .unwrap();
        browser
            .call("browser_type", &args(json!({"text": "hello"})))
            .unwrap();
        browser
            .call("browser_key", &args(json!({"text": "ctrl+a Enter"})))
            .unwrap();
        assert_eq!(
            browser
                .call(
                    "browser_navigate",
                    &args(json!({"url": "file:///etc/passwd"}))
                )
                .unwrap_err()
                .code,
            "invalid_arguments"
        );
        let asked = asked.lock().unwrap();
        assert_eq!(
            asked[0],
            (
                "mcp__pw__browser_navigate".to_owned(),
                json!({"url": "https://example.org"})
            )
        );
        assert_eq!(asked[1].1["modifiers"], json!(["Control"]));
        assert_eq!(
            asked[2].1,
            json!({"element": "element e3", "ref": "e3", "text": "hello"})
        );
        assert_eq!(asked[3].1, json!({"key": "Control+a"}));
        assert_eq!(asked[4].1, json!({"key": "Enter"}));
    }

    /// Playwright MCP 0.0.85 names an element by `target`; its schema says so.
    struct Targeted(std::sync::Arc<std::sync::Mutex<Vec<Value>>>);

    impl RemoteTools for Targeted {
        fn schemas(&self) -> Vec<ToolSchema> {
            let element = json!({"type": "object", "properties": {"element": {"type": "string"},
                                 "target": {"type": "string"}}, "required": ["target"]});
            vec![
                function_schema("mcp__pw__browser_click", "x", element.clone()),
                function_schema("mcp__pw__browser_type", "x", element),
            ]
        }
        fn call(&mut self, _name: &str, arguments: &Args) -> Result<Value, ToolError> {
            self.0
                .lock()
                .unwrap()
                .push(Value::Object(arguments.clone()));
            Ok(json!({"content": "ok"}))
        }
    }

    #[test]
    fn a_server_that_takes_a_target_gets_one() {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let Ok(mut browser) =
            BrowserTools::wrap(Box::new(Targeted(std::sync::Arc::clone(&asked))), "pw")
        else {
            panic!("tools");
        };
        browser
            .call(
                "browser_left_click",
                &args(json!({"target": {"type": "ref", "ref": "e13"}})),
            )
            .unwrap();
        browser
            .call("browser_type", &args(json!({"text": "hi"})))
            .unwrap();
        let asked = asked.lock().unwrap();
        assert_eq!(asked[0], json!({"element": "element e13", "target": "e13"}));
        assert_eq!(
            asked[1],
            json!({"element": "element e13", "target": "e13", "text": "hi"})
        );
    }
}
