// The research-gap analysis as the server sends it with an answer (`laris.gap_analysis`, T293): the papers read,
// the extracted items, the G2 conflicts, every candidate with its filter and the ranking. The chat shows it as tables
// inside the answer; the fields follow `laris_gap::analyze` (snake_case, as serialised).

export type GapRecord = { problem?: string; method?: string; setting?: string; result?: string };
export type GapPaper = {
  id: string; title: string; year?: number | null; read_by: string; chars: number; sections: string[];
  record?: GapRecord | null; error: string;
};
export type GapFound = "verbatim" | "normalized" | "missing" | "no_quote";
export type GapItem = {
  id: string; paper: string; kind: string; text: string; quote: string; found: GapFound; section: string;
};
export type GapClaim = { paper: string; via: string; sentence: string; cue: string };
export type GapConflict = {
  method: string; negative: GapClaim; positive: GapClaim; settings_negative: string[]; settings_positive: string[];
  explained: boolean; explanation: string;
};
export type GapEvidence = { paper: string; via: string; section: string; text: string; verified: boolean };
export type GapCandidate = {
  id: string; rule: string; statement: string; concepts: string[]; papers: string[]; evidence: GapEvidence[];
  status: string; reason: string; detail: string;
};
export type GapRanked = {
  rank: number; gap: string; candidate: string; rule: string; papers: number; primary: boolean; verified: number;
  single: boolean; parts: [number, number, number, number]; score: number;
};
export type GapRuleCount = { generated: number; kept: number; filtered: Record<string, number> };
export type GapCounts = {
  papers: number; papers_parsed: number; items: number; quotes: number; quotes_verbatim: number;
  quotes_normalized: number; quotes_missing: number; tags: number; item_tags: number; edges: number; concepts: number;
  conflict_pairs: number; conflict_pairs_explained: number; rules: Record<string, GapRuleCount>;
};
export type GapAudit = {
  citations: number; citations_nonexistent: number; citations_unchecked: number; quotations: number;
  quotations_fabricated: number; claims: number; claims_uncited: number; absence_claims: number;
  absence_unscoped: number;
};
export type GapAnalysis = {
  title?: string;
  policy_version?: string;
  weights?: { w1: number; w2: number; w3: number; w4: number };
  counts?: Partial<GapCounts>;
  papers?: GapPaper[];
  items?: GapItem[];
  conflicts?: GapConflict[];
  candidates?: GapCandidate[];
  ranking: GapRanked[];
  audit?: Partial<GapAudit>;
};

/** The summary file of one paper read (T295): written by the model from the paper's abstract, introduction, results,
 * limitations and future work. */
export type PaperSummary = {
  id: string; title: string; origin: string; read_by: string; year?: number | null; summary: string;
};

/** A file name for a summary: `P3-semantic-illusion.md`. */
export function summaryFileName(paper: Pick<PaperSummary, "id" | "title">): string {
  const slug = paper.title.normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase()
    .replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 48).replace(/-+$/, "");
  return slug ? `${paper.id}-${slug}.md` : `${paper.id}.md`;
}

/** All summaries in one Markdown file, in reading order, with where each paper came from. */
export function allSummaries(summaries: PaperSummary[], title = "Tóm tắt các bài đã đọc"): string {
  const body = summaries.map((s) => `${s.summary.trim()}\n\n_Nguồn: ${s.origin}${s.year ? ` (${s.year})` : ""}_`);
  return [`# ${title}`, ...body].join("\n\n---\n\n") + "\n";
}

/** What each rule finds, in the words of the run page. */
export const ruleLabels: Record<string, string> = {
  G1: "Hạn chế lặp lại",
  G2: "Mâu thuẫn chưa giải thích",
  G3: "Kết hợp chưa thử",
  G4: "Bằng chứng yếu",
};

/** Why a candidate was filtered. */
export const reasonLabels: Record<string, string> = {
  g1_one_paper: "chỉ một bài nêu",
  g1_addressed: "có bài khác đã giải quyết",
  g1_unverified: "không có trích dẫn kiểm chứng được",
  g2_explained: "mâu thuẫn được giải thích",
  g3_no_common_issue: "hai nhóm bài không có vấn đề chung",
};

export const foundLabels: Record<GapFound, string> = {
  verbatim: "Nguyên văn",
  normalized: "Khớp sau chuẩn hóa",
  missing: "Không có trong bài",
  no_quote: "Không có trích dẫn",
};

/** A statement of the analysis without its Markdown emphasis. */
export function plain(text: string): string {
  return text.replaceAll("**", "");
}

/** A G2 claim read verbatim from the paper's abstract or introduction, not from the model's record. */
export function verbatim(via: string): boolean {
  return /:(abstract|introduction)$/.test(via);
}

/** The ranked gaps with their candidates, in rank order; a rank whose candidate is missing is left out. */
export function rankedGaps(analysis: GapAnalysis): { rank: GapRanked; candidate: GapCandidate }[] {
  const byId = new Map((analysis.candidates ?? []).map((c) => [c.id, c]));
  return [...analysis.ranking]
    .sort((a, b) => a.rank - b.rank)
    .flatMap((rank) => {
      const candidate = byId.get(rank.candidate);
      return candidate ? [{ rank, candidate }] : [];
    });
}
