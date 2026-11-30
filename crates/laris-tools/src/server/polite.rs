//! A transport that behaves as a well-known program should (T298): it reads a page only when the site's
//! `robots.txt` lets its product token do so (RFC 9309), asks one site at most once per interval, and answers a page
//! read again from a cache. With the honest `User-Agent` of the settings (name, version, contact), the site knows
//! who reads it and can allow or refuse it; a refusal is reported as one, never worked around.

use super::web::{Page, WebTransport, host_of};
use crate::error::ToolError;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How [`Polite`] behaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoliteSettings {
    /// Follow `robots.txt`.
    pub respect_robots: bool,
    /// The product token `robots.txt` groups are matched against (`laris`).
    pub robots_agent: String,
    /// Least time between two requests to one host.
    pub host_interval: Duration,
    /// How long a page is answered from the cache; zero keeps none.
    pub cache_ttl: Duration,
    /// Most pages kept.
    pub cache_entries: usize,
}

/// How long a site's `robots.txt` is kept.
const ROBOTS_TTL: Duration = Duration::from_secs(24 * 3600);
/// Most bytes of a `robots.txt` read (RFC 9309 asks for at least 500 KiB).
const ROBOTS_BYTES: usize = 512 * 1024;

/// One rule of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    allow: bool,
    pattern: String,
}

/// What a site's `robots.txt` says to one product token.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Robots {
    /// No file (4xx): everything may be read.
    AllowAll,
    /// The site could not answer (5xx or no answer): nothing may be read for now.
    DisallowAll,
    /// The rules of the group that names the token, else of `*`.
    Rules(Vec<Rule>),
}

impl Robots {
    /// The rules of `text` for `agent`.
    fn parse(text: &str, agent: &str) -> Self {
        let agent = agent.to_ascii_lowercase();
        // groups: (agents, rules); consecutive user-agent lines open one group
        let mut groups: Vec<(Vec<String>, Vec<Rule>)> = Vec::new();
        let mut open = false;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match key.as_str() {
                "user-agent" => {
                    if !open {
                        groups.push((Vec::new(), Vec::new()));
                        open = true;
                    }
                    if let Some(group) = groups.last_mut() {
                        group.0.push(value.to_ascii_lowercase());
                    }
                }
                "allow" | "disallow" => {
                    open = false;
                    if let Some(group) = groups.last_mut()
                        && !value.is_empty()
                    {
                        group.1.push(Rule {
                            allow: key == "allow",
                            pattern: value.to_owned(),
                        });
                    }
                }
                _ => {}
            }
        }
        let named: Vec<Rule> = groups
            .iter()
            .filter(|(agents, _)| {
                agents
                    .iter()
                    .any(|a| a != "*" && agent.starts_with(a.as_str()))
            })
            .flat_map(|(_, rules)| rules.clone())
            .collect();
        let any_named = groups.iter().any(|(agents, _)| {
            agents
                .iter()
                .any(|a| a != "*" && agent.starts_with(a.as_str()))
        });
        if any_named {
            return Self::Rules(named);
        }
        Self::Rules(
            groups
                .iter()
                .filter(|(agents, _)| agents.iter().any(|a| a == "*"))
                .flat_map(|(_, rules)| rules.clone())
                .collect(),
        )
    }

    /// Whether `path` (with its query) may be read: the longest matching rule decides, `allow` on a tie.
    fn allows(&self, path: &str) -> bool {
        match self {
            Self::AllowAll => true,
            Self::DisallowAll => false,
            Self::Rules(rules) => {
                let mut best: Option<(usize, bool)> = None;
                for rule in rules {
                    if matches(&rule.pattern, path) {
                        let length = rule.pattern.len();
                        best = match best {
                            Some((l, a)) if l > length || (l == length && a) => Some((l, a)),
                            _ => Some((length, rule.allow)),
                        };
                    }
                }
                best.is_none_or(|(_, allow)| allow)
            }
        }
    }
}

/// A `robots.txt` pattern: a path prefix where `*` is any run and a final `$` ends the path.
fn matches(pattern: &str, path: &str) -> bool {
    let (body, anchored) = match pattern.strip_suffix('$') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    let pieces: Vec<String> = body.split('*').map(regex::escape).collect();
    let source = format!("^{}{}", pieces.join(".*"), if anchored { "$" } else { "" });
    regex::Regex::new(&source).is_ok_and(|r| r.is_match(path))
}

/// `scheme://authority` and the path with its query of an address.
fn split(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{}://{}", scheme.to_ascii_lowercase(), &rest[..end]);
    let tail = rest[end..].split('#').next().unwrap_or_default();
    let path = if tail.is_empty() || tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_owned()
    };
    Some((origin, path))
}

/// The polite transport over another one.
pub struct Polite {
    inner: Arc<dyn WebTransport>,
    settings: PoliteSettings,
    robots: Mutex<HashMap<String, (Instant, Robots)>>,
    next: Mutex<HashMap<String, Instant>>,
    cache: Mutex<HashMap<(String, String), (Instant, Page)>>,
}

impl Polite {
    /// `inner`, made polite.
    pub fn new(inner: Arc<dyn WebTransport>, settings: PoliteSettings) -> Self {
        Self {
            inner,
            settings,
            robots: Mutex::new(HashMap::new()),
            next: Mutex::new(HashMap::new()),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Waits until `host` may be asked again, and books the next turn.
    fn pace(&self, host: &str) {
        if self.settings.host_interval.is_zero() {
            return;
        }
        let wait = {
            let mut next = self
                .next
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = Instant::now();
            let at = next.get(host).copied().filter(|t| *t > now).unwrap_or(now);
            next.insert(host.to_owned(), at + self.settings.host_interval);
            at - now
        };
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    fn cached(&self, key: &(String, String)) -> Option<Page> {
        if self.settings.cache_ttl.is_zero() {
            return None;
        }
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .get(key)
            .filter(|(at, _)| at.elapsed() < self.settings.cache_ttl)
            .map(|(_, page)| page.clone())
    }

    fn keep(&self, key: (String, String), page: &Page) {
        if self.settings.cache_ttl.is_zero() || page.status >= 500 {
            return;
        }
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache.retain(|_, (at, _)| at.elapsed() < self.settings.cache_ttl);
        while cache.len() >= self.settings.cache_entries.max(1) {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(key, (Instant::now(), page.clone()));
    }

    fn robots_of(&self, origin: &str) -> Robots {
        if let Some((at, robots)) = self
            .robots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(origin)
            && at.elapsed() < ROBOTS_TTL
        {
            return robots.clone();
        }
        let robots = match self.get(&format!("{origin}/robots.txt"), "text/plain") {
            Ok(page) if page.status < 300 => {
                let body = &page.body[..page.body.len().min(ROBOTS_BYTES)];
                Robots::parse(&String::from_utf8_lossy(body), &self.settings.robots_agent)
            }
            // RFC 9309: a missing file allows all; a server error or no answer disallows all for now
            Ok(page) if (400..500).contains(&page.status) => Robots::AllowAll,
            _ => Robots::DisallowAll,
        };
        self.robots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(origin.to_owned(), (Instant::now(), robots.clone()));
        robots
    }
}

impl WebTransport for Polite {
    fn get(&self, url: &str, accept: &str) -> Result<Page, ToolError> {
        let key = (url.to_owned(), accept.to_owned());
        if let Some(page) = self.cached(&key) {
            return Ok(page);
        }
        if let Some(host) = host_of(url) {
            self.pace(&host);
        }
        let page = self.inner.get(url, accept)?;
        self.keep(key, &page);
        Ok(page)
    }

    fn get_with(
        &self,
        url: &str,
        accept: &str,
        headers: &[(String, String)],
    ) -> Result<Page, ToolError> {
        if headers.is_empty() {
            return self.get(url, accept);
        }
        // an API with a key: paced like any site, answers cached by address (the key is not part of the answer)
        let key = (url.to_owned(), accept.to_owned());
        if let Some(page) = self.cached(&key) {
            return Ok(page);
        }
        if let Some(host) = host_of(url) {
            self.pace(&host);
        }
        let page = self.inner.get_with(url, accept, headers)?;
        self.keep(key, &page);
        Ok(page)
    }

    fn allowed(&self, url: &str) -> Result<(), ToolError> {
        if !self.settings.respect_robots {
            return Ok(());
        }
        let Some((origin, path)) = split(url) else {
            return Ok(()); // the transport refuses what is not an address
        };
        if self.robots_of(&origin).allows(&path) {
            return Ok(());
        }
        Err(ToolError::new(
            "robots_disallowed",
            format!(
                "the site's robots.txt does not let {} read this page; it is not read",
                self.settings.robots_agent
            ),
        )
        .with("url", url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# comment
User-agent: *
Disallow: /private
Allow: /private/open
Disallow: /*.pdf$

User-agent: laris
User-agent: other
Disallow: /no-laris
";

    #[test]
    fn the_named_group_wins_over_the_star() {
        let robots = Robots::parse(FILE, "laris");
        assert!(!robots.allows("/no-laris/x"));
        assert!(
            robots.allows("/private"),
            "the star group does not apply to a named agent"
        );
        let anyone = Robots::parse(FILE, "somebot");
        assert!(!anyone.allows("/private/x"));
        assert!(anyone.allows("/private/open/x"), "the longer rule wins");
        assert!(!anyone.allows("/a/b.pdf"));
        assert!(anyone.allows("/a/b.pdf?x=1"), "`$` ends the path");
        assert!(anyone.allows("/"));
    }

    #[test]
    fn patterns_and_addresses() {
        assert!(matches("/a*c", "/abbc/d"));
        assert!(!matches("/a*c$", "/abbc/d"));
        assert!(matches("/a*c$", "/abbc"));
        assert!(matches("/", "/x"));
        assert_eq!(
            split("https://Ex.org:8/a/b?q=1#f"),
            Some(("https://Ex.org:8".to_owned(), "/a/b?q=1".to_owned()))
        );
        assert_eq!(
            split("https://ex.org?q"),
            Some(("https://ex.org".to_owned(), "/?q".to_owned()))
        );
    }

    struct Counting {
        robots: &'static str,
        status: u16,
        asked: Mutex<Vec<String>>,
    }

    impl WebTransport for Counting {
        fn get(&self, url: &str, _accept: &str) -> Result<Page, ToolError> {
            self.asked.lock().unwrap().push(url.to_owned());
            let body = if url.ends_with("/robots.txt") {
                self.robots.as_bytes().to_vec()
            } else {
                b"page".to_vec()
            };
            Ok(Page {
                status: if url.ends_with("/robots.txt") {
                    self.status
                } else {
                    200
                },
                url: url.to_owned(),
                content_type: "text/plain".to_owned(),
                body,
                truncated: false,
            })
        }
    }

    fn polite(robots: &'static str, status: u16) -> (Arc<Counting>, Polite) {
        let inner = Arc::new(Counting {
            robots,
            status,
            asked: Mutex::new(Vec::new()),
        });
        let settings = PoliteSettings {
            respect_robots: true,
            robots_agent: "laris".to_owned(),
            host_interval: Duration::ZERO,
            cache_ttl: Duration::from_secs(60),
            cache_entries: 8,
        };
        (Arc::clone(&inner), Polite::new(inner, settings))
    }

    #[test]
    fn robots_is_asked_once_and_a_page_read_again_comes_from_the_cache() {
        let (inner, polite) = polite("User-agent: *\nDisallow: /x\n", 200);
        assert_eq!(
            polite.allowed("https://a.org/x/1").unwrap_err().code,
            "robots_disallowed"
        );
        assert!(polite.allowed("https://a.org/y").is_ok());
        polite.get("https://a.org/y", "text/html").unwrap();
        polite.get("https://a.org/y", "text/html").unwrap();
        let asked = inner.asked.lock().unwrap();
        assert_eq!(
            *asked,
            vec![
                "https://a.org/robots.txt".to_owned(),
                "https://a.org/y".to_owned()
            ]
        );
    }

    #[test]
    fn a_missing_file_allows_and_a_failing_site_refuses() {
        assert!(polite("", 404).1.allowed("https://a.org/x").is_ok());
        assert_eq!(
            polite("", 503)
                .1
                .allowed("https://a.org/x")
                .unwrap_err()
                .code,
            "robots_disallowed"
        );
    }
}
