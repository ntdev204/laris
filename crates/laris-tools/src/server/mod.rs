//! Server tools (T298): the tools the LARIS server runs inside the answer's tool loop, for every client, as
//! Claude's server tools are run by the platform. Defined here: [`web_search`](crate::names::WEB_SEARCH),
//! [`web_fetch`](crate::names::WEB_FETCH) and the custom [`paper_search`](crate::names::PAPER_SEARCH); the
//! server adds `code_execution` and `advisor`, which need its sandbox and its model.
//!
//! The network is reached the way the web search and fetch of Claude reach it: searches go to APIs made for
//! programs (a SearXNG instance the deployment runs, the MediaWiki API, a works index with the OpenAlex
//! interface), never to the result pages of a search engine; pages are read under an honest name, after the site's
//! `robots.txt`, one request at a time per site, and from a cache when read again ([`Polite`]). A site that
//! refuses is refused, openly.

mod polite;
pub(crate) mod web;

pub use polite::{Polite, PoliteSettings};
pub use web::{Page, PageRenderer, Rendered, WebTransport, blocked};
