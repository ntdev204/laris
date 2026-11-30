import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { makeRequest, readAttachment, streamReply, trailSummary, type Chat } from "./chat.ts";

function splitStream(content: string) {
  const bytes = new TextEncoder().encode(content);
  let offset = 0;
  return new Response(new ReadableStream({
    pull(controller) {
      if (offset === bytes.length) controller.close();
      else controller.enqueue(bytes.subarray(offset, ++offset));
    },
  }));
}

const fixtures = new URL("../../../crates/laris-protocol/tests/fixtures/p1/", import.meta.url);

test("reads the committed P1 chat fixture across arbitrary network boundaries", async () => {
  const sse = await readFile(new URL("chat_text.response.sse", fixtures), "utf8");
  const captured: string[] = [];
  await streamReply(splitStream(sse), (text) => captured.push(text));
  assert.equal(captured.join(""), "Perovskite is stable under encapsulation.");
});

test("handles CRLF and Unicode split across network chunks", async () => {
  const captured: string[] = [];
  const content = ': keep-alive\r\n\r\ndata: {"choices":[{"index":0,"delta":{"content":"Tóm tắt"}}]}\r\n\r\ndata: [DONE]\r\n\r\n';
  await streamReply(splitStream(content), (text) => captured.push(text));
  assert.deepEqual(captured, ["Tóm tắt"]);
});

test("reports an incomplete stream or an upstream error with partial text preserved", async () => {
  const sse = await readFile(new URL("chat_midstream_error.response.sse", fixtures), "utf8");
  let partial = "";
  await assert.rejects(streamReply(splitStream(sse), (text) => { partial += text; }), /gặp lỗi/);
  assert.match(partial, /^Perovskite films/);
  await assert.rejects(streamReply(new Response(": ping\n\n"), () => {}), /kết nối bị ngắt/i);
});

test("sends text file contents and excludes an interrupted assistant turn", async () => {
  const file = await readAttachment(new File(["Hàng,Cột\n1,2"], "dữ liệu.csv"), 1024);
  const chat: Chat = {
    id: "session-1",
    title: "Tài liệu",
    updatedAt: 0,
    messages: [
      { id: "1", role: "user", text: "Đọc tài liệu", attachments: [file] },
      { id: "2", role: "assistant", text: "Dở dang", interrupted: true },
    ],
  };
  assert.deepEqual(JSON.parse(makeRequest(chat)), {
    messages: [{ role: "user", content: 'Đọc tài liệu\n\nTệp đính kèm "dữ liệu.csv":\nHàng,Cột\n1,2' }],
    stream: true,
    laris: {
      kind: "turn", session_id: "session-1",
      documents: [{ name: "dữ liệu.csv", text: "Hàng,Cột\n1,2" }],
    },
  });
});

test("passes on what the server searched and read, and its report", async () => {
  const tools = [{ name: "paper_search", input: "rag", ok: true, sources: [{ title: "A", url: "https://a.org" }] }];
  const content = `data: ${JSON.stringify({ choices: [], laris: { server_tools: tools } })}\n\n`
    + `data: ${JSON.stringify({ choices: [], laris: { server_tools: tools, gap_report: "# R" } })}\n\n`
    + 'data: {"choices":[{"index":0,"delta":{"content":"Xong"}}]}\n\ndata: [DONE]\n\n';
  const metas: unknown[] = [];
  let text = "";
  await streamReply(splitStream(content), (t) => { text += t; }, (meta) => metas.push(meta));
  assert.equal(text, "Xong");
  assert.deepEqual(metas.at(-1), { tools, report: "# R" });
});

test("passes on the analysis behind a research-gap report, for the tables in the answer", async () => {
  const gap = { title: "RAG", ranking: [{ rank: 1, gap: "KT1" }], papers: [], items: [], candidates: [], conflicts: [] };
  const content = `data: ${JSON.stringify({ choices: [], laris: { gap_report: "# R", gap_analysis: gap } })}\n\n`
    + `data: ${JSON.stringify({ choices: [], laris: { gap_analysis: { title: "no ranking" } } })}\n\n`
    + 'data: {"choices":[{"index":0,"delta":{"content":"Xong"}}]}\n\ndata: [DONE]\n\n';
  const metas: unknown[] = [];
  await streamReply(splitStream(content), () => {}, (meta) => metas.push(meta));
  assert.deepEqual(metas, [{ report: "# R", gap }]);
});

test("passes on the steps of the STEM profile as they end, and ignores keep-alive events", async () => {
  const step = (code: string) => ({ stage: "stem", outcome: "ok", ms: 5, code });
  const content = `data: ${JSON.stringify({ choices: [], laris: { steps: [{ stage: "prefilter", outcome: "ok", ms: 1, code: "" }] } })}\n\n`
    + `data: ${JSON.stringify({ choices: [], laris: { steps: [step("filter:pass")] } })}\n\n`
    + `data: ${JSON.stringify({ id: "laris-stem", choices: [] })}\n\n`
    + `data: ${JSON.stringify({ choices: [], laris: { steps: [step("draft:thinking 900 tokens")] } })}\n\n`
    + `data: ${JSON.stringify({ choices: [{ index: 0, delta: { content: "**Answer: 4**" } }] })}\n\ndata: [DONE]\n\n`;
  const metas: unknown[] = [];
  let text = "";
  await streamReply(splitStream(content), (delta) => { text += delta; }, (meta) => metas.push(meta));
  assert.equal(text, "**Answer: 4**");
  assert.deepEqual(metas.at(-1), { stem: [
    { code: "filter:pass", ms: 5, outcome: "ok" },
    { code: "draft:thinking 900 tokens", ms: 5, outcome: "ok" },
  ] });
});

test("rejects unsupported, binary, oversized and invalid UTF-8 files", async () => {
  await assert.rejects(readAttachment(new File(["mock"], "file.docx"), 100), /văn bản UTF-8/);
  await assert.rejects(readAttachment(new File(["mock"], "file.pdf"), 2), /dung lượng/);
  await assert.rejects(readAttachment(new File(["\0"], "file.txt"), 100), /nhị phân/);
  await assert.rejects(readAttachment(new File(["mock"], "file.txt"), 2), /dung lượng/);
  await assert.rejects(readAttachment(new File([Uint8Array.of(0xff)], "file.txt"), 100), TypeError);
});

test("passes on the summary file of each paper read, dropping malformed entries", async () => {
  const good = { id: "P1", title: "A", origin: "a.pdf", read_by: "attachment", summary: "# P1: A" };
  const content = `data: ${JSON.stringify({ choices: [], laris: { paper_summaries: [good, { id: 2 }] } })}\n\n`
    + 'data: {"choices":[{"index":0,"delta":{"content":"Xong"}}]}\n\ndata: [DONE]\n\n';
  const metas: unknown[] = [];
  await streamReply(splitStream(content), () => {}, (meta) => metas.push(meta));
  assert.deepEqual(metas, [{ summaries: [good] }]);
});

test("the trail line names what the server did", () => {
  const t = (name: string, ok = true) => ({ name, ok });
  assert.equal(trailSummary([t("browser_navigate"), t("browser_left_click")]), "Đã dùng trình duyệt · 2 thao tác");
  assert.equal(trailSummary([t("web_search"), t("web_fetch"), t("web_fetch", false)], true), "Đang tìm và đọc · 1 lượt tìm · 1 tài liệu");
  assert.equal(
    trailSummary([t("paper_search"), t("browser_get_page_text")]),
    "Đã tìm và đọc · 1 lượt tìm · 0 tài liệu · 1 thao tác trình duyệt",
  );
});

test("a chat goes straight to the server when its address is set (T306)", async () => {
  const { chatEndpoint } = await import("./config.ts");
  assert.equal(chatEndpoint("https://server.example.org"), "https://server.example.org/v1/laris/chat");
  assert.equal(chatEndpoint("https://server.example.org/"), "https://server.example.org/v1/laris/chat");
  assert.equal(chatEndpoint(""), "/api/chat");
  assert.equal(chatEndpoint("ftp://server.example.org"), "/api/chat");
  assert.equal(chatEndpoint("https://user:secret@server.example.org"), "/api/chat");
});
