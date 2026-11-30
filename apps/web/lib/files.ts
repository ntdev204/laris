// The files of a chat for the side panel (T302): what the user uploaded and what the system wrote for its answers
// (the summary of each paper, all summaries together, the research-gap report).
import { allSummaries, summaryFileName, type GapAnalysis, type PaperSummary } from "./gap-view.ts";

export type ChatFile = {
  key: string; name: string; text: string; origin: "upload" | "system"; kind: "markdown" | "text"; note: string;
};
type FileMessage = {
  id: string; role: "user" | "assistant"; text: string;
  attachments?: { id: string; name: string; text: string; readBy?: string }[];
  report?: string; gap?: GapAnalysis; summaries?: PaperSummary[];
};

const markdown = (name: string) => /\.(md|markdown)$/i.test(name);

/** Every uploaded file, then every file the system wrote, in the order of the chat; a later copy of a file of the same
 * name and content is left out. */
export function chatFiles(messages: FileMessage[]): { uploads: ChatFile[]; generated: ChatFile[] } {
  const uploads: ChatFile[] = [];
  const generated: ChatFile[] = [];
  const seen = new Set<string>();
  const push = (list: ChatFile[], file: ChatFile) => {
    const key = `${file.origin}\u0000${file.name}\u0000${file.text.length}`;
    if (seen.has(key)) return;
    seen.add(key);
    list.push(file);
  };
  for (const m of messages) {
    for (const a of m.attachments ?? []) {
      push(uploads, {
        key: `${m.id}:${a.id}`, name: a.name, text: a.text, origin: "upload",
        kind: markdown(a.name) ? "markdown" : "text", note: a.readBy ? `đọc bằng ${a.readBy}` : "",
      });
    }
    if (m.role !== "assistant") continue;
    const summaries = m.summaries ?? [];
    for (const s of summaries) {
      push(generated, {
        key: `${m.id}:${s.id}`, name: summaryFileName(s), text: s.summary.trim() + "\n", origin: "system",
        kind: "markdown", note: `tóm tắt ${s.id}`,
      });
    }
    if (summaries.length > 1) {
      push(generated, {
        key: `${m.id}:all`, name: "tom-tat-cac-bai.md", text: allSummaries(summaries, m.gap?.title), origin: "system",
        kind: "markdown", note: `${summaries.length} bài`,
      });
    }
    if (m.report) {
      push(generated, {
        key: `${m.id}:report`, name: "bao-cao-khoang-trong.md", text: m.report, origin: "system", kind: "markdown",
        note: "báo cáo phân tích",
      });
    }
  }
  return { uploads, generated };
}

/** The size of a text as people read it: `12 KB`. */
export function textSize(text: string): string {
  const bytes = new TextEncoder().encode(text).length;
  return bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${Math.round(bytes / 1024)} KB` : `${(bytes / 1048576).toFixed(1)} MB`;
}
