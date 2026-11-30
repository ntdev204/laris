"use client";
// The research-gap analysis of one answer, inside the chat (T293): the ranked gaps with their evidence, the papers
// read, the extracted items, the conflicts, every candidate and the audit, and the system's full report. It replaces
// the shared run page for chat answers: each answer carries its own analysis. Since T297 it also has what the run
// page shows of the knowledge graph: the concept map, the links of each paper and the score of each gap.
import { useState, type ReactNode } from "react";
import { CheckCircle2, ChevronDown, CircleAlert, Download, FileSearch, FileText, Quote } from "lucide-react";
import Markdown from "react-markdown";
import { answerSource, rehypePlugins, remarkPlugins } from "@/lib/markdown";
import { KnowledgeGraph } from "@/components/gap/knowledge-graph";
import {
  allSummaries, conceptRows, facetLabels, foundLabels, linkRows, paperHeading, plain, rankedGaps, reasonLabels, relationLabels,
  ruleLabels, summaryFileName, verbatim,
  type GapAnalysis, type GapFound, type PaperSummary,
} from "@/lib/gap-view";

type Tab = "gaps" | "summaries" | "papers" | "items" | "concepts" | "links" | "conflicts" | "candidates" | "ranking"
  | "audit" | "report";

/** Hands the viewer a Markdown file. */
function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "text/markdown;charset=utf-8" }));
  const link = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** The summary file of each paper read (T295), in reading order, each one downloadable as Markdown. */
function Summaries({ summaries, title }: { summaries: PaperSummary[]; title?: string }) {
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2 text-sm text-muted-foreground">
        <span>Mỗi bài được đọc theo thứ tự tóm tắt → giới thiệu → kết quả → hạn chế → hướng phát triển, rồi tóm tắt thành một tệp .md.</span>
        <button type="button" className="gap-action" onClick={() => download("tom-tat-cac-bai.md", allSummaries(summaries, title))}>
          <Download className="size-3.5" /> Tải tất cả (.md)
        </button>
      </div>
      <ol className="gap-scroll space-y-3">
        {summaries.map((s) => (
          <li key={s.id}>
            <details className="group rounded-xl border bg-card">
              <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-3">
                <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                <span className="gap-pill gap-pill-accent font-semibold">{s.id}</span>
                <span className="min-w-0 flex-1 text-sm font-medium">{s.title}</span>
                <span className="shrink-0 text-xs text-muted-foreground">
                  {s.read_by === "attachment" ? "tệp đính kèm" : s.year ?? ""}
                </span>
              </summary>
              <div className="border-t px-4 pb-4 pt-3">
                <div className="mb-3 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                  <FileText className="size-3.5" /><span>{summaryFileName(s)}</span>
                  {/^https?:/.test(s.origin) && (
                    <a href={s.origin} target="_blank" rel="noreferrer noopener" className="text-primary hover:underline">nguồn</a>
                  )}
                  <button type="button" className="gap-action ml-auto" onClick={() => download(summaryFileName(s), s.summary.trim() + "\n")}>
                    <Download className="size-3.5" /> Tải .md
                  </button>
                </div>
                <div className="markdown text-[0.95rem]">
                  <Markdown remarkPlugins={remarkPlugins} rehypePlugins={rehypePlugins} skipHtml>{answerSource(s.summary)}</Markdown>
                </div>
              </div>
            </details>
          </li>
        ))}
      </ol>
    </div>
  );
}

/** A scrolling table; the columns in `wide` hold prose and keep a readable width. */
function Table({ head, rows, wide = [] }: { head: string[]; rows: ReactNode[][]; wide?: number[] }) {
  if (!rows.length) return <p className="py-6 text-center text-sm text-muted-foreground">Không có dữ liệu.</p>;
  return (
    <div className="gap-table">
      <table>
        <thead><tr>{head.map((h) => <th key={h}>{h}</th>)}</tr></thead>
        <tbody>{rows.map((row, i) => (
          <tr key={i}>{row.map((cell, j) => <td key={j} className={wide.includes(j) ? "gap-wide" : undefined}>{cell}</td>)}</tr>
        ))}</tbody>
      </table>
    </div>
  );
}

function Found({ found }: { found: GapFound }) {
  const ok = found === "verbatim" || found === "normalized";
  return <span className={`gap-pill ${ok ? "gap-pill-ok" : "gap-pill-warn"}`}>{foundLabels[found] ?? found}</span>;
}

function Stat({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="text-lg font-semibold tabular-nums leading-tight">{value}</div>
      <div className="text-xs text-muted-foreground">{label}</div>
    </div>
  );
}

function Gaps({ analysis }: { analysis: GapAnalysis }) {
  const gaps = rankedGaps(analysis);
  const titles = new Map((analysis.papers ?? []).map((p) => [p.id, p.title]));
  if (!gaps.length) {
    return <p className="py-6 text-center text-sm text-muted-foreground">Các bài đã đọc không cho khoảng trống nào qua được bộ lọc.</p>;
  }
  return (
    <ol className="gap-scroll space-y-3">
      {gaps.map(({ rank, candidate }) => (
        <li key={rank.gap} className="rounded-xl border bg-card p-4">
          <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
            <span className="gap-pill gap-pill-accent font-semibold">{rank.gap}</span>
            <span className="text-muted-foreground">{rank.rule} · {ruleLabels[rank.rule] ?? rank.rule}</span>
            <span className="ml-auto tabular-nums text-muted-foreground" title="Điểm xếp hạng s(g), chỉ để sắp thứ tự">
              s = {rank.score}
            </span>
          </div>
          <p className="text-[0.95rem] leading-relaxed">{plain(candidate.statement)}</p>
          <div className="mt-2 flex flex-wrap gap-1.5">
            {candidate.papers.map((id) => (
              <span key={id} className="gap-pill" title={titles.get(id)}>{id}</span>
            ))}
            {candidate.concepts.map((c) => <span key={c} className="gap-pill gap-pill-muted">{c}</span>)}
          </div>
          {!!candidate.evidence.length && (
            <details className="group mt-3">
              <summary className="flex cursor-pointer list-none items-center gap-1 text-sm text-muted-foreground hover:text-foreground">
                <ChevronDown className="size-4 transition-transform group-open:rotate-180" />
                {candidate.evidence.length} bằng chứng · {rank.verified} trích dẫn kiểm chứng
              </summary>
              <ul className="mt-2 space-y-2">
                {candidate.evidence.map((e, i) => (
                  <li key={i} className="flex gap-2 text-sm">
                    <Quote className="mt-1 size-3.5 shrink-0 text-muted-foreground" />
                    <div className="min-w-0">
                      <span className="font-medium">{e.paper}</span>
                      <span className="text-muted-foreground"> · {e.section}</span>
                      {e.verified
                        ? <CheckCircle2 className="ml-1 inline size-3.5 text-emerald-600" aria-label="Đã kiểm chứng" />
                        : null}
                      <p className="text-muted-foreground">“{e.text}”</p>
                    </div>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </li>
      ))}
    </ol>
  );
}

export function GapPanel({ analysis, report, summaries }: {
  analysis?: GapAnalysis; report?: string; summaries?: PaperSummary[];
}) {
  const summaryTab: [Tab, string, number | undefined][] = summaries?.length
    ? [["summaries", "Tóm tắt bài", summaries.length]] : [];
  const tabs: [Tab, string, number | undefined][] = analysis
    ? [
      ["gaps", "Khoảng trống", analysis.ranking.length],
      ...summaryTab,
      ["papers", "Bài báo", analysis.papers?.length],
      ["items", "Hạn chế & hướng", analysis.items?.length],
      ["concepts", "Khái niệm", conceptRows(analysis).length],
      ["links", "Liên kết tri thức", analysis.edges?.length],
      ["conflicts", "Mâu thuẫn", analysis.conflicts?.length],
      ["candidates", "Ứng viên", analysis.candidates?.length],
      ["ranking", "Xếp hạng", analysis.ranking.length],
      ["audit", "Kiểm toán", undefined],
      ...(report ? [["report", "Báo cáo", undefined] as [Tab, string, undefined]] : []),
    ]
    : [...summaryTab, ...(report ? [["report", "Báo cáo", undefined] as [Tab, string, undefined]] : [])];
  // until the viewer picks a tab, the first one shows: the summaries while papers are read, the gaps once analysed
  const [picked, setTab] = useState<Tab | null>(null);
  const [open, setOpen] = useState(true);
  const [linkView, setLinkView] = useState<"graph" | "table">("graph");
  if (!analysis && !report && !summaries?.length) return null;
  const tab = picked && tabs.some(([key]) => key === picked) ? picked : tabs[0][0];
  const c = analysis?.counts ?? {};
  const quotesOk = (c.quotes_verbatim ?? 0) + (c.quotes_normalized ?? 0);
  // the heading is the paper read (T302); the kind of analysis and its scope go below it
  const heading = paperHeading(analysis?.papers ?? summaries ?? []);

  return (
    <section className="gap-panel" aria-label="Phân tích khoảng trống nghiên cứu">
      <button type="button" className="flex w-full items-center gap-3 px-4 py-3 text-left" onClick={() => setOpen(!open)}
        aria-expanded={open}>
        <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary">
          <FileSearch className="size-4" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-semibold leading-snug">
            {heading?.title ?? analysis?.title ?? "Phân tích khoảng trống nghiên cứu"}
            {!!heading?.others && <span className="font-normal text-muted-foreground"> và {heading.others} bài khác</span>}
          </span>
          <span className="block text-xs text-muted-foreground">
            {heading ? "Phân tích khoảng trống nghiên cứu · " : ""}
            {analysis ? "khoảng trống trong các bài đã đọc, không phải toàn bộ tài liệu"
              : `đã đọc và tóm tắt ${summaries?.length ?? 0} bài, đang đọc tiếp…`}
          </span>
        </span>
        <ChevronDown className={`size-4 shrink-0 text-muted-foreground transition-transform ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <div className="border-t px-4 pb-4 pt-3">
          {analysis && (
            <div className="mb-4 grid grid-cols-2 gap-3 sm:grid-cols-4">
              <Stat label="Bài đọc được" value={`${c.papers_parsed ?? "?"}/${c.papers ?? "?"}`} />
              <Stat label="Hạn chế & hướng" value={c.items ?? "?"} />
              <Stat label="Trích dẫn có thật" value={`${quotesOk}/${c.quotes ?? 0}`} />
              <Stat label="Khoảng trống" value={analysis.ranking.length} />
            </div>
          )}
          {tabs.length > 1 && (
            <div role="tablist" aria-label="Phần của phân tích" className="gap-tabs">
              {tabs.map(([key, label, count]) => (
                <button key={key} type="button" role="tab" aria-selected={tab === key}
                  data-active={tab === key} onClick={() => setTab(key)}>
                  {label}{count !== undefined && <span className="tabular-nums opacity-60"> {count}</span>}
                </button>
              ))}
            </div>
          )}
          <div role="tabpanel" className="mt-3">
            {analysis && tab === "gaps" && <Gaps analysis={analysis} />}
            {tab === "summaries" && summaries?.length ? <Summaries summaries={summaries} title={analysis?.title} /> : null}
            {analysis && tab === "papers" && (
              <Table head={["Mã", "Tiêu đề", "Năm", "Bài toán", "Phương pháp", "Bối cảnh", "Kết quả", "Đọc bằng", "Các phần", "Lỗi"]}
                wide={[1, 3, 4, 5, 6]}
                rows={(analysis.papers ?? []).map((p) => [
                  <b key="id">{p.id}</b>, p.title, p.year ?? "—", p.record?.problem || "—", p.record?.method || "—",
                  p.record?.setting || "—", p.record?.result || "—", p.read_by, p.sections.join(", ") || "—", p.error || "—",
                ])} />
            )}
            {analysis && tab === "items" && (
              <Table head={["Mục", "Loại", "Diễn giải", "Trích dẫn", "Kiểm chứng", "Phần"]} wide={[2, 3]}
                rows={(analysis.items ?? []).map((i) => [
                  <b key="id">{i.id}</b>, i.kind === "limitation" ? "Hạn chế" : "Hướng phát triển", i.text,
                  i.quote ? <q key="q">{i.quote}</q> : "—", <Found key="f" found={i.found} />, i.section,
                ])} />
            )}
            {analysis && tab === "concepts" && <Concepts analysis={analysis} />}
            {analysis && tab === "links" && (
              <div className="space-y-2">
                <div className="flex gap-1 text-xs" role="group" aria-label="Cách xem liên kết">
                  {(["graph", "table"] as const).map((v) => (
                    <button key={v} type="button" data-active={linkView === v} onClick={() => setLinkView(v)}
                      className="rounded-full border px-2.5 py-1 data-[active=true]:bg-foreground data-[active=true]:text-background">
                      {v === "graph" ? "Đồ thị" : "Bảng"}
                    </button>
                  ))}
                </div>
                {linkView === "graph" ? <KnowledgeGraph analysis={analysis} /> : (
                  <Table head={["Bài", "Quan hệ", "Khái niệm"]} wide={[2]}
                    rows={linkRows(analysis).map((l) => [
                      <b key="p">{l.paper}</b>, relationLabels[l.relation] ?? l.relation,
                      <span key="c" className="flex flex-wrap gap-1">
                        {l.concepts.map((c) => <span key={c} className="gap-pill gap-pill-muted">{c}</span>)}
                      </span>,
                    ])} />
                )}
              </div>
            )}
            {analysis && tab === "ranking" && (
              <Table head={["Hạng", "KT", "Luật", "Số bài", "w₁·bài", "w₂·[G1∨G2]", "Trích kiểm chứng", "w₃·trích", "−w₄·[1 bài]", "s(g)", "Phát biểu"]}
                wide={[10]}
                rows={[...analysis.ranking].sort((a, b) => a.rank - b.rank).map((r) => [
                  r.rank, <b key="g">{r.gap}</b>, r.rule, r.papers, r.parts[0], r.parts[1], r.verified, r.parts[2], r.parts[3],
                  <b key="s">{r.score}</b>,
                  plain((analysis.candidates ?? []).find((k) => k.id === r.candidate)?.statement ?? ""),
                ])} />
            )}
            {analysis && tab === "conflicts" && (
              <Table head={["Phương pháp", "Bài nêu không được (−)", "Bài nêu được (+)", "Kết luận"]} wide={[1, 2, 3]}
                rows={(analysis.conflicts ?? []).map((k) => [
                  k.method,
                  <span key="n"><b>{k.negative.paper}</b> {verbatim(k.negative.via) ? `“${k.negative.sentence}”` : k.negative.sentence}</span>,
                  <span key="p"><b>{k.positive.paper}</b> {k.positive.sentence}</span>,
                  <span key="e" className={k.explained ? "text-muted-foreground" : "font-medium text-destructive"}>
                    {k.explained ? k.explanation : `Chưa giải thích: ${k.explanation}`}
                  </span>,
                ])} />
            )}
            {analysis && tab === "candidates" && (
              <Table head={["Ứng viên", "Luật", "Phát biểu", "Bài", "Trạng thái"]} wide={[2]}
                rows={(analysis.candidates ?? []).map((k) => [
                  <b key="id">{k.id}</b>, k.rule, plain(k.statement), k.papers.join(", "),
                  k.status === "kept"
                    ? <span key="s" className="gap-pill gap-pill-ok">Giữ</span>
                    : <span key="s" className="text-muted-foreground">Loại: {reasonLabels[k.reason] ?? k.reason}</span>,
                ])} />
            )}
            {analysis && tab === "audit" && <Audit analysis={analysis} />}
            {tab === "report" && report && (
              <div className="markdown text-[0.95rem]">
                <Markdown remarkPlugins={remarkPlugins} rehypePlugins={rehypePlugins} skipHtml>{answerSource(report)}</Markdown>
              </div>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

/** The concept map: which paper names which concept, facet by facet, with the number of concept tags. */
function Concepts({ analysis }: { analysis: GapAnalysis }) {
  const rows = conceptRows(analysis);
  const papers = (analysis.papers ?? []).map((p) => p.id);
  if (!rows.length) {
    return <p className="py-6 text-center text-sm text-muted-foreground">Không có khái niệm nào khớp với các bài đã đọc.</p>;
  }
  const c = analysis.counts ?? {};
  return (
    <div className="space-y-2">
      <p className="text-xs text-muted-foreground">
        {c.tags ?? analysis.tags?.length ?? 0} nhãn khái niệm ({c.item_tags ?? "?"} trên mục hạn chế/hướng) ·{" "}
        {c.edges ?? analysis.edges?.length ?? 0} cạnh tri thức · {c.concepts ?? rows.length} khái niệm
      </p>
      <Table head={["Khía cạnh", "Khái niệm", ...papers, "Số bài"]} wide={[1]}
        rows={rows.map((r) => [
          facetLabels[r.facet] ?? r.facet, <b key="c">{r.concept}</b>,
          ...papers.map((id) => (r.papers.includes(id) ? <span key={id} className="text-primary">●</span> : "")),
          r.papers.length,
        ])} />
    </div>
  );
}

function Audit({ analysis }: { analysis: GapAnalysis }) {
  const a = analysis.audit ?? {};
  const rules = Object.entries(analysis.counts?.rules ?? {});
  const flag = (n?: number) => (n ? <b className="text-destructive">{n}</b> : <span>{n ?? "—"}</span>);
  return (
    <div className="space-y-4">
      <div>
        <h4 className="mb-2 flex items-center gap-1.5 text-sm font-semibold">
          <CircleAlert className="size-4 text-muted-foreground" /> Kiểm toán báo cáo của hệ thống
        </h4>
        <Table head={["Trích dẫn", "Không tồn tại", "Đoạn trích", "Trích bịa", "Khẳng định", "Không trích dẫn", "\"Chưa ai làm\" không giới hạn"]}
          rows={[[a.citations ?? "—", flag(a.citations_nonexistent), a.quotations ?? "—", flag(a.quotations_fabricated),
            a.claims ?? "—", a.claims_uncited ?? "—", flag(a.absence_unscoped)]]} />
      </div>
      <div>
        <h4 className="mb-2 text-sm font-semibold">Ứng viên theo luật</h4>
        <Table head={["Luật", "Sinh ra", "Bị loại", "Lý do", "Giữ lại"]} wide={[3]}
          rows={rules.map(([rule, n]) => [
            `${rule} · ${ruleLabels[rule] ?? ""}`, n.generated,
            Object.values(n.filtered ?? {}).reduce((x, y) => x + y, 0),
            Object.entries(n.filtered ?? {}).map(([k, v]) => `${reasonLabels[k] ?? k}: ${v}`).join("; ") || "—",
            n.kept,
          ])} />
      </div>
      {analysis.weights && (
        <p className="text-xs text-muted-foreground">
          s(g) = {analysis.weights.w1}·số bài + {analysis.weights.w2}·[G1 hoặc G2] + {analysis.weights.w3}·trích dẫn kiểm
          chứng − {analysis.weights.w4}·[chỉ một bài]. Điểm chỉ sắp thứ tự trình bày, không đo giá trị khoa học.
          {analysis.policy_version ? ` Chính sách ${analysis.policy_version}.` : ""}
        </p>
      )}
    </div>
  );
}
