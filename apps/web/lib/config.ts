// The address the browser sends a chat to (T306): the server itself, so an answer may stream as long as it takes.
// Only an http(s) origin without credentials; anything else keeps the `/api/chat` proxy.
export function chatEndpoint(server = process.env.LARIS_SERVER_URL): string {
  try {
    const url = new URL("/v1/laris/chat", server);
    if (["https:", "http:"].includes(url.protocol) && !url.username && !url.password) return url.toString();
  } catch {}
  return "/api/chat";
}

// Match the Rust gateway default unless the deployment sets a lower limit.
export const maxRequestBytes = Number(process.env.LARIS_WEB_MAX_REQUEST_BYTES ?? 1_048_576);
if (!Number.isSafeInteger(maxRequestBytes) || maxRequestBytes <= 0) {
  throw new Error("LARIS_WEB_MAX_REQUEST_BYTES must be a positive integer");
}
