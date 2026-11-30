"use client";
// The files of a chat, in a panel on the right (T302): what the user uploaded and what the system wrote (the summary
// of each paper, all summaries, the research-gap report). A file opens in a preview and downloads as it is.
import { useState } from "react";
import { Download, FileText, FileUp, Sparkles, X } from "lucide-react";
import Markdown from "react-markdown";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { textSize, type ChatFile } from "@/lib/files";
import { answerSource, rehypePlugins, remarkPlugins } from "@/lib/markdown";

/** Hands the viewer a file. */
export function downloadText(name: string, text: string) {
  const type = /\.(md|markdown)$/i.test(name) ? "text/markdown;charset=utf-8" : "text/plain;charset=utf-8";
  const url = URL.createObjectURL(new Blob([text], { type }));
  const link = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** A PDF was read to text by the server: its download is that text. */
function downloadName(file: ChatFile): string {
  return file.origin === "upload" && /\.pdf$/i.test(file.name) ? file.name.replace(/\.pdf$/i, ".txt") : file.name;
}

function Section({ title, icon: Icon, files, empty, onOpen }: {
  title: string; icon: typeof FileText; files: ChatFile[]; empty: string; onOpen: (f: ChatFile) => void;
}) {
  return (
    <section className="px-2 py-3">
      <h3 className="mb-1 flex items-center gap-2 px-2 text-xs font-medium text-muted-foreground">
        <Icon className="size-3.5" /> {title}
        <span className="ml-auto tabular-nums">{files.length}</span>
      </h3>
      {files.length ? (
        <ul>
          {files.map((f) => (
            <li key={f.key} className="group/file relative">
              <button type="button" className="file-row pr-10" onClick={() => onOpen(f)} title={f.name}>
                <FileText className="size-4 shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate">{f.name}</span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {[f.note, textSize(f.text)].filter(Boolean).join(" · ")}
                  </span>
                </span>
              </button>
              <Button variant="ghost" size="icon-xs" aria-label={`Tải ${f.name}`}
                className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground opacity-0 group-hover/file:opacity-100 focus-visible:opacity-100"
                onClick={() => downloadText(downloadName(f), f.text)}>
                <Download />
              </Button>
            </li>
          ))}
        </ul>
      ) : <p className="px-2 py-1 text-sm text-muted-foreground">{empty}</p>}
    </section>
  );
}

function Lists({ uploads, generated, onOpen }: { uploads: ChatFile[]; generated: ChatFile[]; onOpen: (f: ChatFile) => void }) {
  return (
    <div className="min-h-0 flex-1 divide-y overflow-y-auto">
      <Section title="Tệp tải lên" icon={FileUp} files={uploads} empty="Chưa có tệp nào được tải lên." onOpen={onOpen} />
      <Section title="Tệp hệ thống tạo" icon={Sparkles} files={generated}
        empty="Tóm tắt bài báo và báo cáo sẽ hiện ở đây." onOpen={onOpen} />
    </div>
  );
}

export function FilesPanel({ uploads, generated, open, mobile, onClose }: {
  uploads: ChatFile[]; generated: ChatFile[]; open: boolean; mobile: boolean; onClose: () => void;
}) {
  const [preview, setPreview] = useState<ChatFile | null>(null);
  const lists = <Lists uploads={uploads} generated={generated} onOpen={setPreview} />;
  return (
    <>
      {mobile ? (
        <Sheet open={open} onOpenChange={(o) => { if (!o) onClose(); }}>
          <SheetContent side="right" className="w-[min(22rem,90vw)] gap-0 bg-sidebar p-0">
            <SheetHeader className="border-b">
              <SheetTitle>Tệp</SheetTitle>
              <SheetDescription>Tệp tải lên và tệp hệ thống tạo trong cuộc chat này.</SheetDescription>
            </SheetHeader>
            {lists}
          </SheetContent>
        </Sheet>
      ) : open && (
        <aside className="files-panel" aria-label="Tệp của cuộc chat">
          <div className="flex h-13 shrink-0 items-center gap-2 border-b px-4">
            <span className="flex-1 text-sm font-semibold">Tệp</span>
            <Button variant="ghost" size="icon-sm" aria-label="Đóng bảng tệp" onClick={onClose}><X /></Button>
          </div>
          {lists}
        </aside>
      )}
      <Dialog open={!!preview} onOpenChange={(o) => { if (!o) setPreview(null); }}>
        {preview && (
          <DialogContent className="flex max-h-[85vh] flex-col gap-3 sm:max-w-3xl">
            <DialogHeader>
              <DialogTitle className="break-all pr-6">{preview.name}</DialogTitle>
              <DialogDescription>
                {preview.origin === "upload" ? "Tệp tải lên" : "Tệp hệ thống tạo"}
                {preview.note ? ` · ${preview.note}` : ""} · {textSize(preview.text)}
              </DialogDescription>
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-y-auto rounded-lg border p-4">
              {preview.kind === "markdown" ? (
                <div className="markdown text-[0.95rem]">
                  <Markdown remarkPlugins={remarkPlugins} rehypePlugins={rehypePlugins} skipHtml>{answerSource(preview.text)}</Markdown>
                </div>
              ) : <pre className="whitespace-pre-wrap break-words text-sm">{preview.text}</pre>}
            </div>
            <div className="flex justify-end">
              <Button variant="outline" size="sm" onClick={() => downloadText(downloadName(preview), preview.text)}>
                <Download /> Tải xuống
              </Button>
            </div>
          </DialogContent>
        )}
      </Dialog>
    </>
  );
}
