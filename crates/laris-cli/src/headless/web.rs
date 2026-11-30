//! A web transport over the async web client (T255, SR-H17): public pages only. The terminal client runs no web tool
//! since T298; the live test of the server's web tools uses it.

use laris_model_client::WebClient;
use laris_tools::{Page, ToolError, WebTransport};
use std::sync::Arc;
use tokio::runtime::Runtime;

/// Lets the sync tools use the async web client.
pub struct WebBridge {
    /// The client.
    pub client: WebClient,
    /// The runtime the client's requests run on.
    pub runtime: Arc<Runtime>,
}

impl WebTransport for WebBridge {
    fn get(&self, url: &str, accept: &str) -> Result<Page, ToolError> {
        self.get_with(url, accept, &[])
    }

    fn get_with(
        &self,
        url: &str,
        accept: &str,
        headers: &[(String, String)],
    ) -> Result<Page, ToolError> {
        let page = self
            .runtime
            .block_on(self.client.get_with(url, accept, headers))
            .map_err(|e| ToolError::new(e.code, e.message))?;
        Ok(Page {
            status: page.status,
            url: page.url,
            content_type: page.content_type,
            body: page.body,
            truncated: page.truncated,
        })
    }
}
