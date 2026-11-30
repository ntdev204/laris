"use client";
// The research-gap analysis of one answer, inside the chat (T293): the ranked gaps with their evidence, the papers
// read, the extracted items, the conflicts, every candidate and the audit, and the system's full report. It replaces
// the shared run page for chat answers: each answer carries its own analysis.
import { useState, type ReactNode } from "react";
import { CheckCircle2, ChevronDown, CircleAlert, FileSearch, Quote } from "lucide-react";
import Markdown from "react-markdown";
import { answerSource, rehypePlugins, remarkPlugins } from "@/lib/markdown";
import {
  foundLabels, plain, rankedGaps, reasonLabels, ruleLabels, verbatim,
  type GapAnalysis, type GapFound,
} from "@/lib/gap-view";

type Tab = "gaps" | "papers" | "items" | "conflicts" | "candidates" | "audit" | "report";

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
      <div className="truncate text-xs text-muted-foreground">{label}</div>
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

export function GapPanel({ analysis, report }: { analysis?: GapAnalysis; report?: string }) {
  const tabs: [Tab, string, number | undefined][] = analysis
    ? [
      ["gaps", "Khoảng trống", analysis.ranking.length],
      ["papers", "Bài báo", analysis.papers?.length],
      ["items", "Hạn chế & hướng", analysis.items?.length],
      ["conflicts", "Mâu thuẫn", analysis.conflicts?.length],
      ["candidates", "Ứng viên", analysis.candidates?.length],
      ["audit", "Kiểm toán", undefined],
      ...(report ? [["report", "Báo cáo", undefined] as [Tab, string, undefined]] : []),
    ]
    : [["report", "Báo cáo", undefined]];
  const [tab, setTab] = useState<Tab>(tabs[0][0]);
  const [open, setOpen] = useState(true);
  if (!analysis && !report) return null;
  const c = analysis?.counts ?? {};
  const quotesOk = (c.quotes_verbatim ?? 0) + (c.quotes_normalized ?? 0);

  return (
    <section className="gap-panel" aria-label="Phân tích khoảng trống nghiên cứu">
      <button type="button" className="flex w-full items-center gap-3 px-4 py-3 text-left" onClick={() => setOpen(!open)}
        aria-expanded={open}>
        <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary">
          <FileSearch className="size-4" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-semibold">Phân tích khoảng trống nghiên cứu</span>
          <span className="block truncate text-xs text-muted-foreground">
            {analysis?.title ? `${analysis.title} · ` : ""}khoảng trống trong các bài đã đọc, không phải toàn bộ tài liệu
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
            {analysis && tab === "papers" && (
              <Table head={["Mã", "Tiêu đề", "Năm", "Đọc bằng", "Các phần", "Lỗi"]} wide={[1]}
                rows={(analysis.papers ?? []).map((p) => [
                  <b key="id">{p.id}</b>, p.title, p.year ?? "—", p.read_by, p.sections.join(", ") || "—", p.error || "—",
                ])} />
            )}
            {analysis && tab === "items" && (
              <Table head={["Mục", "Loại", "Diễn giải", "Trích dẫn", "Kiểm chứng", "Phần"]} wide={[2, 3]}
                rows={(analysis.items ?? []).map((i) => [
                  <b key="id">{i.id}</b>, i.kind === "limitation" ? "Hạn chế" : "Hướng phát triển", i.text,
                  i.quote ? <q key="q">{i.quote}</q> : "—", <Found key="f" found={i.found} />, i.section,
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
