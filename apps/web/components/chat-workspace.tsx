"use client";

import {
  useEffect, useLayoutEffect, useRef, useState,
  type ChangeEvent, type DragEvent, type FormEvent, type KeyboardEvent,
} from "react";
import {
  ArrowUp, BookOpen, Check, ChevronRight, Copy, FileSearch, FileText, Globe, KeyRound, ListChecks, Loader2,
  MoreHorizontal, PanelRight, Paperclip, Pencil, RotateCcw, Search, SquarePen, Square, Trash2, X,
} from "lucide-react";
import Markdown from "react-markdown";
import { FilesPanel } from "@/components/files-panel";
import { GapPanel } from "@/components/gap/gap-panel";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import {
  InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput, InputGroupTextarea,
} from "@/components/ui/input-group";
import { Label } from "@/components/ui/label";
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupLabel, SidebarHeader,
  SidebarInset, SidebarMenu, SidebarMenuAction, SidebarMenuButton, SidebarMenuItem,
  SidebarProvider, SidebarTrigger, useSidebar,
} from "@/components/ui/sidebar";
import {
  fileAccept, makeRequest, readAttachment, streamReply, type Attachment, type Chat, type GapAnalysis, type Message, type PaperSummary,
  type StemStep,
  type ToolRecord,
  trailSummary,
} from "@/lib/chat";
import { chatFiles } from "@/lib/files";
import { readHistory, writeHistory } from "@/lib/history";
import { answerSource, rehypePlugins, remarkPlugins } from "@/lib/markdown";

const emptyDraft = { text: "", files: [] as Attachment[], issue: "" };
const suggestions = [
  {
    icon: FileSearch, label: "Tìm khoảng trống nghiên cứu", hint: "Đọc bài báo, lập bảng và xếp hạng khoảng trống",
    text: "Tìm khoảng trống nghiên cứu về phát hiện ảo giác trong RAG, trích dẫn từng bài.",
  },
  { icon: BookOpen, label: "Hiểu một chủ đề", hint: "Giải thích chi tiết kèm ví dụ", text: "Giải thích chi tiết, kèm ví dụ: " },
  { icon: ListChecks, label: "Lập kế hoạch", hint: "Kế hoạch tìm hiểu từng bước", text: "Giúp mình lập kế hoạch tìm hiểu về: " },
  { icon: FileText, label: "Đọc tài liệu", hint: "Tóm tắt tệp PDF hoặc văn bản", text: "Đọc tài liệu mình đính kèm, trình bày các ý chính và nhận xét." },
];
type Draft = typeof emptyDraft;
type Modal = "key" | "rename" | "delete";
type LiveReply = {
  chatId: string; text: string; tools?: ToolRecord[]; report?: string; gap?: GapAnalysis; summaries?: PaperSummary[];
  stem?: StemStep[];
};

/** What each step of the STEM profile is (T284); the code after the colon is the step's outcome. */
const stemLabels: Record<string, string> = {
  filter: "Lọc câu hỏi",
  notes: "Ghi chú từ bộ não",
  brain_only: "Trả lời từ một nguồn chắc chắn",
  model_free: "Bộ giải, không dùng mô hình",
  draft: "Bản nháp của mô hình",
  retry: "Bản nháp lại, ngắn hơn",
  conclude: "Kết luận một bản nháp bị cắt",
  formalise: "Mô hình viết bài toán cho bộ giải",
  repair: "Sửa lỗi hình thức của bài toán",
  solver: "Bộ giải",
  crosscheck: "Đối chiếu số liệu với đề bài",
  sample: "Thêm một bản nháp",
  vote: "Biểu quyết giữa các bản nháp",
  review: "Mô hình xem lại",
  notes_check: "Đối chiếu với ghi chú",
};

/** The steps the server's STEM profile took for an answer, as they ended (T284). */
function StemTrail({ steps, running }: { steps?: StemStep[]; running?: boolean }) {
  if (!steps?.length) return null;
  return (
    <details className="trail group" open={running}>
      <summary>
        {running ? <Loader2 className="size-3.5 animate-spin" /> : <ChevronRight className="size-3.5 transition-transform group-open:rotate-90" />}
        <ListChecks className="size-3.5" />
        {running ? "Đang giải" : "Đã giải"} · {steps.length} bước
      </summary>
      <ol className="trail-body space-y-1">
        {steps.map((step, index) => {
          const [name, ...rest] = step.code.split(":");
          return (
            <li key={index}>
              <span className="text-foreground">{stemLabels[name] ?? name}</span>
              {rest.length > 0 && <span className="text-muted-foreground"> · {rest.join(":")}</span>}
              {step.ms >= 1000 && <span className="text-muted-foreground"> · {(step.ms / 1000).toFixed(1)} s</span>}
            </li>
          );
        })}
      </ol>
    </details>
  );
}

const toolLabels: Record<string, string> = {
  paper_search: "Tìm bài báo (OpenAlex)",
  web_search: "Tìm trên web",
  web_fetch: "Đọc",
  code_execution: "Chạy mã",
  advisor: "Hỏi cố vấn",
  browser_navigate: "Trình duyệt: mở trang",
  browser_read_page: "Trình duyệt: xem trang",
  browser_get_page_text: "Trình duyệt: đọc chữ",
  browser_left_click: "Trình duyệt: bấm",
  browser_right_click: "Trình duyệt: bấm chuột phải",
  browser_double_click: "Trình duyệt: bấm đúp",
  browser_hover: "Trình duyệt: rê chuột",
  browser_scroll_to: "Trình duyệt: cuộn tới",
  browser_type: "Trình duyệt: gõ",
  browser_key: "Trình duyệt: phím",
  browser_form_input: "Trình duyệt: điền biểu mẫu",
  browser_wait: "Trình duyệt: chờ",
  browser_new_tab: "Trình duyệt: tab mới",
  browser_list_tabs: "Trình duyệt: các tab",
  browser_switch_tab: "Trình duyệt: đổi tab",
  browser_close_tab: "Trình duyệt: đóng tab",
  analyze_research_gaps: "Phân tích khoảng trống (G1–G4)",
  ReadDocument: "Đọc và tóm tắt tệp đính kèm",
};

/** What the server searched and read for an answer, as one quiet line that opens to the list. */
function ToolTrail({ tools, running }: { tools?: ToolRecord[]; running?: boolean }) {
  if (!tools?.length) return null;
  return (
    <details className="trail group" open={running}>
      <summary>
        {running ? <Loader2 className="size-3.5 animate-spin" /> : <ChevronRight className="size-3.5 transition-transform group-open:rotate-90" />}
        <Globe className="size-3.5" />
        {trailSummary(tools, running)}
      </summary>
      <ol className="trail-body space-y-2">
        {tools.map((tool, index) => (
          <li key={index}>
            <div className="flex flex-wrap items-baseline gap-x-2">
              <span className="text-foreground">{toolLabels[tool.name] ?? tool.name}</span>
              {tool.paper_id && <Badge variant="outline">{tool.paper_id}</Badge>}
              <span className="break-words">{tool.input}</span>
              {!tool.ok && <span className="text-destructive">không đọc được: {tool.error}</span>}
            </div>
            {!!tool.sources?.length && tool.name !== "web_fetch" && (
              <ul className="mt-1 space-y-0.5">
                {tool.sources.slice(0, 10).map((source, i) => (
                  <li key={i} className="truncate">
                    <a href={source.url} target="_blank" rel="noreferrer noopener"
                      className="text-primary underline-offset-2 hover:underline">{source.title}</a>
                    {source.year ? <span> ({source.year})</span> : null}
                  </li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ol>
    </details>
  );
}

/** An answer as Markdown with typeset LaTeX (T291); images show only their description. */
function AnswerMarkdown({ text }: { text: string }) {
  return (
    <Markdown remarkPlugins={remarkPlugins} rehypePlugins={rehypePlugins} skipHtml components={{
      img: ({ alt }) => alt ? <span>{alt}</span> : null,
    }}>{answerSource(text)}</Markdown>
  );
}

/** One answer: what was searched, the STEM steps, the research-gap analysis (T293) and the text. */
function Reply({ message, live: running }: {
  message: Pick<Message, "text" | "tools" | "report" | "gap" | "summaries" | "stem">; live?: boolean;
}) {
  const waiting = running && !message.text;
  return (
    <>
      <ToolTrail tools={message.tools} running={waiting && !message.gap} />
      <StemTrail steps={message.stem} running={waiting} />
      {(message.gap || message.report || !!message.summaries?.length) && (
        <GapPanel analysis={message.gap} report={message.report} summaries={message.summaries} />
      )}
      <div className="markdown">
        {message.text ? <AnswerMarkdown text={message.text} /> : running && (
          <span className="thinking" role="status">
            {message.gap ? "Đang viết báo cáo…"
              : message.summaries?.length ? `Đã tóm tắt ${message.summaries.length} bài, đang tìm và đọc tiếp…`
              : message.tools?.length ? "Đang đọc tài liệu…"
              : message.stem?.length ? "Đang giải bài, có thể mất vài phút…" : "Đang suy nghĩ…"}
          </span>
        )}
      </div>
    </>
  );
}

export function ChatWorkspace({ maxRequestBytes, chatUrl }: { maxRequestBytes: number; chatUrl: string }) {
  return (
    <SidebarProvider className="h-dvh min-h-0 overflow-hidden">
      <Workspace maxRequestBytes={maxRequestBytes} chatUrl={chatUrl} />
    </SidebarProvider>
  );
}

function Workspace({ maxRequestBytes, chatUrl }: { maxRequestBytes: number; chatUrl: string }) {
  const [chats, setChats] = useState<Chat[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [storageIssue, setStorageIssue] = useState("");
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [issues, setIssues] = useState<Record<string, string>>({});
  const [search, setSearch] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [modal, setModal] = useState<{ kind: Modal; chat?: Chat } | null>(null);
  const [copiedId, setCopiedId] = useState("");
  const [dragging, setDragging] = useState(false);
  const [reading, setReading] = useState<string[]>([]);
  const [live, setLive] = useState<LiveReply | null>(null);
  // the files panel (T302): open on a wide screen once the chat has a file, until the viewer closes it
  const [filesOpen, setFilesOpen] = useState<boolean | null>(null);
  const controller = useRef<AbortController | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const prompt = useRef<HTMLTextAreaElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const dragDepth = useRef(0);
  const { isMobile, setOpenMobile } = useSidebar();

  const chat = chats.find(({ id }) => id === selectedId);
  const draftKey = selectedId ?? "";
  const draft = drafts[draftKey] ?? emptyDraft;
  const active = live?.chatId === selectedId;
  const issue = selectedId ? issues[selectedId] : "";
  const last = chat?.messages.at(-1);
  const matching = chats.filter(({ title }) => title.toLowerCase().includes(search.trim().toLowerCase()));
  const readingDraft = reading.includes(draftKey);
  const files = chatFiles([
    ...(chat?.messages ?? []),
    ...(active && live ? [{ id: "live", role: "assistant" as const, ...live }] : []),
  ]);
  const fileCount = files.uploads.length + files.generated.length;
  const showFiles = !!chat && (filesOpen ?? (!isMobile && fileCount > 0));

  useEffect(() => {
    let mounted = true;
    void readHistory().then(
      (saved) => { if (mounted) setChats(saved); },
      () => { if (mounted) setStorageIssue("Không đọc được lịch sử lưu trên trình duyệt."); },
    ).finally(() => { if (mounted) setLoaded(true); });
    return () => {
      mounted = false;
      controller.current?.abort();
    };
  }, []);

  function persist(item: Chat | string) {
    void writeHistory(item).catch(() => {
      setStorageIssue("Trình duyệt không lưu được thay đổi lịch sử. Chat vẫn mở trong tab này.");
    });
  }

  useLayoutEffect(() => {
    if (follow.current && viewport.current) viewport.current.scrollTop = viewport.current.scrollHeight;
  }, [chat, selectedId, live, issue]);

  function openChat(id: string | null) {
    follow.current = true;
    setSelectedId(id);
    if (isMobile) setOpenMobile(false);
  }

  function updateDraft(key: string, patch: Partial<Draft>) {
    setDrafts((current) => ({ ...current, [key]: { ...(current[key] ?? emptyDraft), ...patch } }));
  }

  async function addFiles(files: File[]) {
    if (!files.length || readingDraft) return;
    const existingBytes = new Blob(draft.files.map(({ text }) => text)).size;
    if (files.reduce((sum, file) => sum + file.size, existingBytes) > maxRequestBytes) {
      updateDraft(draftKey, { issue: "Các tệp vượt quá giới hạn dung lượng của máy chủ." });
      return;
    }
    setReading((current) => [...current, draftKey]);
    const results = await Promise.allSettled(files.map((file) => readAttachment(file, maxRequestBytes, apiKey)));
    setDrafts((current) => {
      const previous = current[draftKey] ?? emptyDraft;
      const attachments = [...previous.files];
      const failures = new Set<string>();
      for (const result of results) {
        if (result.status === "fulfilled") attachments.push(result.value);
        else failures.add(result.reason instanceof TypeError ? "Tệp phải có mã hóa UTF-8." : result.reason.message);
      }
      return {
        ...current, [draftKey]: { ...previous, files: attachments, issue: [...failures].join(" ") },
      };
    });
    setReading((current) => current.filter((key) => key !== draftKey));
  }

  function chooseFiles(event: ChangeEvent<HTMLInputElement>) {
    void addFiles(Array.from(event.currentTarget.files ?? []));
    event.currentTarget.value = "";
  }

  function dropFiles(event: DragEvent) {
    if (!event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    dragDepth.current = 0;
    setDragging(false);
    void addFiles(Array.from(event.dataTransfer.files));
  }

  async function run(next: Chat, requestBody: string) {
    const abort = new AbortController();
    controller.current = abort;
    setIssues((current) => ({ ...current, [next.id]: "" }));
    setLive({ chatId: next.id, text: "" });
    let text = "";
    let interrupted = false;
    let tools: ToolRecord[] | undefined;
    let report: string | undefined;
    let gap: GapAnalysis | undefined;
    let summaries: PaperSummary[] | undefined;
    let stem: StemStep[] | undefined;
    try {
      // straight to the server (T306): no proxy in between cuts an answer that thinks for long
      const headers = new Headers({
        "Content-Type": "application/json", Accept: "text/event-stream", "X-Laris-Protocol": "2",
      });
      if (apiKey) headers.set("Authorization", `Bearer ${apiKey}`);
      const init: RequestInit = {
        method: "POST", headers, body: requestBody, signal: abort.signal, cache: "no-store", redirect: "error",
      };
      let response: Response;
      try {
        response = await fetch(chatUrl, init);
      } catch (error) {
        // the browser refused the direct call before the server saw it (Chrome's local network access when the
        // server's name resolves to a private address, or a missing CORS origin): the same chat goes through the
        // proxy, which ends an answer at the host's function limit (T307)
        if (abort.signal.aborted || chatUrl === "/api/chat" || !(error instanceof TypeError)) throw error;
        response = await fetch("/api/chat", init);
      }
      await streamReply(response, (delta) => {
        text += delta;
        setLive({ chatId: next.id, text, tools, report, gap, summaries, stem });
      }, (meta) => {
        tools = meta.tools ?? tools;
        report = meta.report ?? report;
        gap = meta.gap ?? gap;
        summaries = meta.summaries ?? summaries;
        stem = meta.stem ?? stem;
        setLive({ chatId: next.id, text, tools, report, gap, summaries, stem });
      });
    } catch (error) {
      interrupted = true;
      const message = abort.signal.aborted
        ? "Đã dừng phản hồi."
        : error instanceof TypeError || error instanceof SyntaxError
          ? "Kết nối hoặc phản hồi có lỗi. Bạn có thể thử lại."
          : error instanceof Error ? error.message : "Không gửi được tin nhắn.";
      setIssues((current) => ({ ...current, [next.id]: message }));
    } finally {
      if (text || tools?.length || summaries?.length) {
        const reply: Message = {
          id: crypto.randomUUID(), role: "assistant", text, interrupted,
          ...(tools?.length ? { tools } : {}), ...(report ? { report } : {}), ...(gap ? { gap } : {}),
          ...(summaries?.length ? { summaries } : {}),
          ...(stem?.length ? { stem } : {}),
        };
        const finished = { ...next, messages: [...next.messages, reply] };
        setChats((current) => current.map((item) => item.id === next.id ? finished : item));
        persist(finished);
      }
      controller.current = null;
      setLive(null);
    }
  }

  function send(event: FormEvent) {
    event.preventDefault();
    if (!loaded || controller.current || readingDraft || (!draft.text.trim() && !draft.files.length)) return;
    const text = draft.text.trim();
    const message: Message = {
      id: crypto.randomUUID(), role: "user", text, attachments: draft.files,
    };
    const title = Array.from((text || draft.files[0]?.name || "").replace(/\s+/g, " ")).slice(0, 80).join("");
    const next: Chat = chat
      ? { ...chat, updatedAt: Date.now(), messages: [...chat.messages, message] }
      : { id: crypto.randomUUID(), title, updatedAt: Date.now(), messages: [message] };
    const body = makeRequest(next);
    if (new Blob([body]).size > maxRequestBytes) {
      updateDraft(draftKey, { issue: "Chat vượt quá giới hạn dung lượng. Hãy bớt tệp hoặc tạo chat mới." });
      return;
    }
    setChats((current) => [next, ...current.filter(({ id }) => id !== next.id)]);
    persist(next);
    updateDraft(draftKey, emptyDraft);
    openChat(next.id);
    void run(next, body);
  }

  function retry() {
    if (controller.current || !chat || !last || (last.role !== "user" && !last.interrupted)) return;
    const next = last.interrupted ? { ...chat, messages: chat.messages.slice(0, -1) } : chat;
    const body = makeRequest(next);
    if (new Blob([body]).size > maxRequestBytes) {
      setIssues((current) => ({ ...current, [next.id]: "Chat vượt quá giới hạn dung lượng của máy chủ." }));
      return;
    }
    follow.current = true;
    setChats((current) => current.map((item) => item.id === next.id ? next : item));
    persist(next);
    void run(next, body);
  }

  function onPromptKey(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      event.currentTarget.form?.requestSubmit();
    }
  }

  function submitModal(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!modal) return;
    const value = String(new FormData(event.currentTarget).get("value") ?? "").trim();
    if (modal.kind === "key") setApiKey(value);
    if (modal.kind === "rename" && value) {
      const item = chats.find(({ id }) => id === modal.chat?.id);
      if (item && item.id !== live?.chatId) {
        const renamed = { ...item, title: value };
        setChats((current) => current.map((chat) => chat.id === item.id ? renamed : chat));
        persist(renamed);
      }
    }
    if (modal.kind === "delete" && modal.chat && modal.chat.id !== live?.chatId) {
      const id = modal.chat.id;
      persist(id);
      setChats((current) => current.filter((item) => item.id !== id));
      setDrafts(({ [id]: discarded, ...current }) => current);
      setIssues(({ [id]: discarded, ...current }) => current);
      if (selectedId === id) openChat(null);
    }
    setModal(null);
  }

  async function copy(message: Message) {
    try {
      await navigator.clipboard.writeText(message.text);
      setCopiedId(message.id);
    } catch {
      if (selectedId) setIssues((current) => ({ ...current, [selectedId]: "Không sao chép được vào clipboard." }));
    }
  }

  // Before the first message the composer is tall, its buttons on a row below the text; in a chat it is one line,
  // attach and send beside the text, and grows with what is typed.
  const compact = !!chat;
  const attachButton = (
    <InputGroupButton type="button" variant="ghost" size="icon-sm" className="shrink-0 rounded-full text-muted-foreground"
      onClick={() => fileInput.current?.click()} disabled={readingDraft}
      aria-label={readingDraft ? "Đang đọc tệp" : "Đính kèm tệp"}
      title="PDF hoặc tệp văn bản UTF-8: TXT, Markdown, CSV, JSON…">
      {readingDraft ? <Loader2 className="animate-spin" /> : <Paperclip />}
    </InputGroupButton>
  );
  const sendButton = active ? (
    <InputGroupButton type="button" size="icon-sm" variant="default" className="shrink-0 rounded-full" aria-label="Dừng phản hồi"
      onClick={() => controller.current?.abort()}><Square className="size-3 fill-current" /></InputGroupButton>
  ) : (
    <InputGroupButton type="submit" size="icon-sm" variant="default" className="shrink-0 rounded-full" aria-label="Gửi tin nhắn"
      disabled={!loaded || !!live || readingDraft || (!draft.text.trim() && !draft.files.length)}><ArrowUp /></InputGroupButton>
  );
  const textarea = (
    <InputGroupTextarea
      ref={prompt}
      rows={compact ? 1 : 2}
      aria-label="Tin nhắn"
      placeholder={compact ? "Hỏi tiếp…" : "Hỏi bất cứ điều gì, hoặc đính kèm bài báo…"}
      value={draft.text}
      onChange={(event) => updateDraft(draftKey, { text: event.target.value, issue: "" })}
      onKeyDown={onPromptKey}
      className={compact
        ? "max-h-52 min-h-0 resize-none px-1 py-1.5 !text-base leading-6"
        : "max-h-52 min-h-12 resize-none px-4 pt-3.5 pb-1 !text-base"}
    />
  );

  const composer = (
    <form onSubmit={send}>
      <input ref={fileInput} type="file" multiple accept={fileAccept} onChange={chooseFiles}
        hidden aria-label="Chọn tệp văn bản" />
      <InputGroup className="composer h-auto flex-col">
        {draft.files.length > 0 && (
          <div className="flex w-full flex-wrap gap-2 px-3 pt-3">
            {draft.files.map((file) => (
              <Badge key={file.id} variant="secondary" className="h-8 max-w-full gap-2 rounded-lg pl-2.5 pr-1">
                <FileText /><span className="truncate" title={file.name}>{file.name}</span>
                <Button type="button" variant="ghost" size="icon-xs" aria-label={`Bỏ tệp ${file.name}`}
                  onClick={() => updateDraft(draftKey, { files: draft.files.filter(({ id }) => id !== file.id), issue: "" })}>
                  <X />
                </Button>
              </Badge>
            ))}
          </div>
        )}
        {compact ? (
          <div className="flex w-full items-end gap-1 p-2">
            {attachButton}
            {textarea}
            {sendButton}
          </div>
        ) : (
          <>
            {textarea}
            <div className="flex w-full items-center justify-between px-2.5 pb-2.5">
              {attachButton}
              {sendButton}
            </div>
          </>
        )}
      </InputGroup>
      {draft.issue && <p className="mt-2 text-sm text-destructive" role="alert">{draft.issue}</p>}
    </form>
  );

  return (
    <>
      <Sidebar collapsible="offcanvas">
        <SidebarHeader className="gap-3 border-b border-sidebar-border p-3">
          <div className="flex h-9 items-center justify-between pl-2">
            <span className="flex items-center gap-2 font-semibold tracking-tight">
              <span className="brand-dot" aria-hidden="true" /> Laris
            </span>
            <Button variant="ghost" size="icon-sm" aria-label="Chat mới" title="Chat mới" onClick={() => openChat(null)}>
              <SquarePen />
            </Button>
          </div>
          <InputGroup className="sidebar-search h-9">
            <InputGroupAddon><Search /></InputGroupAddon>
            <InputGroupInput
              aria-label="Tìm cuộc chat"
              placeholder="Tìm cuộc chat"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </InputGroup>
        </SidebarHeader>
        <SidebarContent className="px-1">
          <SidebarGroup>
            <SidebarGroupLabel>Gần đây</SidebarGroupLabel>
            <SidebarMenu>
              {matching.map((item) => (
                <SidebarMenuItem key={item.id}>
                  <SidebarMenuButton
                    isActive={item.id === selectedId}
                    aria-current={item.id === selectedId ? "page" : undefined}
                    onClick={() => openChat(item.id)}
                    title={item.title}
                  >
                    {live?.chatId === item.id && <Loader2 className="animate-spin" />}
                    <span>{item.title}</span>
                  </SidebarMenuButton>
                  <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                      <SidebarMenuAction showOnHover aria-label={`Tùy chọn cho ${item.title}`}><MoreHorizontal /></SidebarMenuAction>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start">
                      <DropdownMenuItem disabled={live?.chatId === item.id} onSelect={() => setModal({ kind: "rename", chat: item })}>
                        <Pencil /> Đổi tên
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        variant="destructive"
                        disabled={live?.chatId === item.id}
                        onSelect={() => setModal({ kind: "delete", chat: item })}
                      >
                        <Trash2 /> Xóa chat
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
            {matching.length === 0 && (
              <p className="px-2 py-2 text-sm text-muted-foreground">
                {search ? "Không tìm thấy cuộc chat." : "Chưa có cuộc chat nào."}
              </p>
            )}
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter className="gap-1 border-t border-sidebar-border p-3">
          <Button variant="ghost" size="sm" className="justify-start text-muted-foreground" onClick={() => setModal({ kind: "key" })}>
            <KeyRound /> {apiKey ? "Đổi khóa API" : "Khóa API"}
          </Button>
          <p className="px-2.5 text-xs text-muted-foreground">Lịch sử lưu trong trình duyệt này.</p>
        </SidebarFooter>
      </Sidebar>

      <SidebarInset className="min-h-0 min-w-0">
        <header className="flex h-13 shrink-0 items-center gap-2 border-b px-3 sm:px-4">
          <SidebarTrigger aria-label="Mở hoặc đóng thanh bên" />
          <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">{chat?.title ?? ""}</span>
          {live && !active && (
            <Button variant="ghost" size="sm" onClick={() => openChat(live.chatId)}>
              <Loader2 className="animate-spin" /> Đang trả lời
            </Button>
          )}
          {chat && (
            <Button variant={showFiles ? "secondary" : "ghost"} size="sm" className="text-muted-foreground"
              aria-pressed={showFiles} aria-label={showFiles ? "Ẩn bảng tệp" : "Hiện bảng tệp"} title="Tệp của cuộc chat"
              onClick={() => setFilesOpen(!showFiles)}>
              <PanelRight /> <span className="tabular-nums">{fileCount}</span>
            </Button>
          )}
        </header>
        {storageIssue && <Alert className="mx-auto mt-2 w-auto max-w-[95%]" role="status">
          <AlertDescription>{storageIssue}</AlertDescription>
        </Alert>}
        <div
          className={`relative flex min-h-0 flex-1 flex-col ${chat ? "" : "justify-center overflow-y-auto"}`}
          onDragEnter={(event) => {
            if (!event.dataTransfer.types.includes("Files")) return;
            event.preventDefault();
            dragDepth.current += 1;
            setDragging(true);
          }}
          onDragOver={(event) => { if (event.dataTransfer.types.includes("Files")) event.preventDefault(); }}
          onDragLeave={() => {
            dragDepth.current = Math.max(0, dragDepth.current - 1);
            if (dragDepth.current === 0) setDragging(false);
          }}
          onDrop={dropFiles}
        >
          {dragging && (
            <div className="pointer-events-none absolute inset-3 z-10 grid place-items-center rounded-2xl border-2 border-dashed border-primary/60 bg-background/90 text-base font-medium backdrop-blur-sm">
              Thả tệp PDF hoặc văn bản để đính kèm
            </div>
          )}
          {chat ? (
            <>
              <div
                ref={viewport}
                className="min-h-0 flex-1 overflow-y-auto"
                onScroll={(event) => {
                  const { scrollHeight, clientHeight, scrollTop } = event.currentTarget;
                  follow.current = scrollHeight - clientHeight - scrollTop < 80;
                }}
                aria-label="Nội dung cuộc chat"
                tabIndex={0}
              >
                <ol className="mx-auto flex w-full max-w-4xl flex-col gap-8 px-4 pt-4 pb-10 sm:px-6">
                  {chat.messages.map((message) => (
                    <li key={message.id} className={message.role === "user" ? "flex justify-end" : "group/reply min-w-0"}>
                      {message.role === "user" ? (
                        <div className="user-message border">
                          <span className="sr-only">Bạn</span>
                          {!!message.attachments?.length && (
                            <div className="mb-2 flex flex-wrap justify-end gap-1.5">
                              {message.attachments.map((file) => (
                                <Badge key={file.id} variant="outline" className="max-w-full bg-background" title={file.name}>
                                  <FileText /><span className="truncate">{file.name}</span>
                                </Badge>
                              ))}
                            </div>
                          )}
                          <p className="whitespace-pre-wrap break-words">{message.text}</p>
                        </div>
                      ) : (
                        <>
                          <span className="sr-only">Laris</span>
                          <Reply message={message} />
                          {message.interrupted && <p className="mt-2 text-sm text-muted-foreground">Phản hồi chưa hoàn tất</p>}
                          <div className="mt-1 flex gap-0.5 opacity-60 transition-opacity group-hover/reply:opacity-100">
                            <Button variant="ghost" size="icon-sm" className="text-muted-foreground"
                              aria-label={copiedId === message.id ? "Đã sao chép" : "Sao chép phản hồi"}
                              onClick={() => void copy(message)}>
                              {copiedId === message.id ? <Check /> : <Copy />}
                            </Button>
                          </div>
                        </>
                      )}
                    </li>
                  ))}
                  {active && live && (
                    <li className="min-w-0">
                      <span className="sr-only">Laris</span>
                      <Reply message={live} live />
                    </li>
                  )}
                </ol>
              </div>
              <div className="composer-dock">
                <div className="mx-auto w-full max-w-4xl px-4 pb-3 sm:px-6">
                  {issue && <Alert className="mb-2" role="status"><AlertDescription>{issue}</AlertDescription></Alert>}
                  {!active && last && (last.interrupted || last.role === "user") && (
                    <Button variant="outline" size="sm" className="mb-2 rounded-full" disabled={!!live} onClick={retry}>
                      <RotateCcw /> Thử lại
                    </Button>
                  )}
                  {composer}
                  <p className="mt-2 hidden text-center text-xs text-muted-foreground sm:block">
                    Enter để gửi · Shift + Enter để xuống dòng
                  </p>
                </div>
              </div>
            </>
          ) : (
            <section className="mx-auto w-full max-w-2xl shrink-0 px-4 py-8 sm:px-6">
              <h1 className="mb-6 text-center text-2xl font-semibold tracking-tight sm:text-3xl">Bạn muốn tìm hiểu gì?</h1>
              {issue && <Alert className="mb-2" role="status"><AlertDescription>{issue}</AlertDescription></Alert>}
              {composer}
              <div className="mt-4 grid gap-2 sm:grid-cols-2">
                {suggestions.map(({ icon: Icon, label, hint, text }) => (
                  <button key={label} type="button" className="suggestion"
                    onClick={() => {
                      updateDraft(draftKey, { text });
                      prompt.current?.focus();
                    }}>
                    <Icon className="size-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0">
                      <span className="block text-sm font-medium">{label}</span>
                      <span className="block text-xs text-muted-foreground">{hint}</span>
                    </span>
                  </button>
                ))}
              </div>
            </section>
          )}
        </div>
      </SidebarInset>

      {chat && (
        <FilesPanel uploads={files.uploads} generated={files.generated} open={showFiles} mobile={isMobile}
          onClose={() => setFilesOpen(false)} />
      )}

      <Dialog open={!!modal} onOpenChange={(open) => { if (!open) setModal(null); }}>
        {modal && (
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{modal.kind === "key" ? "Khóa API Laris" : modal.kind === "rename" ? "Đổi tên chat" : "Xóa cuộc chat?"}</DialogTitle>
              <DialogDescription>
                {modal.kind === "key" ? "Khóa chỉ dùng trong tab này. Bạn cần nhập lại sau khi tải lại trang." :
                  modal.kind === "rename" ? "Tên dùng để tìm lại cuộc chat trong lịch sử." :
                    "Lịch sử và nội dung tệp đính kèm của cuộc chat này sẽ bị xóa khỏi trình duyệt."}
              </DialogDescription>
            </DialogHeader>
            <form onSubmit={submitModal} className="grid gap-4">
              {modal.kind !== "delete" && (
                <div className="grid gap-2">
                  <Label htmlFor="dialog-value">{modal.kind === "key" ? "Khóa API" : "Tên cuộc chat"}</Label>
                  <Input id="dialog-value" name="value" maxLength={modal.kind === "rename" ? 80 : undefined}
                    defaultValue={modal.kind === "key" ? apiKey : modal.chat?.title}
                    type={modal.kind === "key" ? "password" : "text"}
                    autoComplete="off" required={modal.kind === "rename"} />
                </div>
              )}
              <DialogFooter>
                <Button type="button" variant="outline" onClick={() => setModal(null)}>Hủy</Button>
                <Button type="submit" variant={modal.kind === "delete" ? "destructive" : "default"}>
                  {modal.kind === "delete" ? "Xóa chat" : "Lưu"}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        )}
      </Dialog>
    </>
  );
}
