import assert from "node:assert/strict";
import { test } from "node:test";
import { plain, rankedGaps, verbatim, type GapAnalysis } from "./gap-view.ts";

const candidate = (id: string) => ({
  id, rule: "G1", statement: `**${id}**`, concepts: [], papers: ["P1"], evidence: [], status: "kept", reason: "", detail: "",
});
const ranked = (rank: number, id: string) => ({
  rank, gap: `KT${rank}`, candidate: id, rule: "G1", papers: 1, primary: true, verified: 0, single: true,
  parts: [1, 1, 0, -1] as [number, number, number, number], score: 1,
});

test("pairs each ranked gap with its candidate in rank order and drops a rank without one", () => {
  const analysis: GapAnalysis = {
    ranking: [ranked(2, "C2"), ranked(1, "C1"), ranked(3, "C9")],
    candidates: [candidate("C1"), candidate("C2")],
  };
  assert.deepEqual(rankedGaps(analysis).map(({ rank, candidate }) => [rank.gap, candidate.id]), [["KT1", "C1"], ["KT2", "C2"]]);
});

test("strips emphasis and tells a verbatim G2 claim", () => {
  assert.equal(plain("**a** b"), "a b");
  assert.ok(verbatim("P1:abstract"));
  assert.ok(!verbatim("P1:result"));
});

test("names a summary file after its paper and joins all summaries in reading order", async () => {
  const { allSummaries, summaryFileName } = await import("./gap-view.ts");
  assert.equal(summaryFileName({ id: "P3", title: "The Semantic Illusion: Certified Limits!" }), "P3-the-semantic-illusion-certified-limits.md");
  assert.equal(summaryFileName({ id: "P1", title: "Phát hiện ảo giác" }), "P1-phat-hien-ao-giac.md");
  assert.equal(summaryFileName({ id: "P2", title: "…" }), "P2.md");
  const md = allSummaries([
    { id: "P1", title: "A", origin: "https://a.org/a.pdf", read_by: "pdf", year: 2025, summary: "# P1: A\nx" },
    { id: "P2", title: "B", origin: "b.pdf", read_by: "attachment", summary: "# P2: B\ny" },
  ]);
  assert.ok(md.indexOf("# P1: A") < md.indexOf("# P2: B"));
  assert.ok(md.includes("_Nguồn: https://a.org/a.pdf (2025)_"));
});

test("lists the concept map by facet and groups the knowledge links by paper and relation", async () => {
  const { conceptRows, linkRows } = await import("./gap-view.ts");
  const analysis: GapAnalysis = {
    ranking: [],
    concepts: { issue: { Cost: ["P2"] }, method: { Probing: ["P10", "P2", "P2"] } },
    edges: [
      { paper: "P10", relation: "uses method", concept: "Probing", facet: "method", via: "P10:method" },
      { paper: "P2", relation: "uses method", concept: "Probing", facet: "method", via: "P2:method" },
      { paper: "P2", relation: "uses method", concept: "Probing", facet: "method", via: "P2-L1" },
      { paper: "P2", relation: "states limitation about", concept: "Cost", facet: "issue", via: "P2-L1" },
    ],
  };
  assert.deepEqual(conceptRows(analysis), [
    { facet: "method", concept: "Probing", papers: ["P2", "P10"] },
    { facet: "issue", concept: "Cost", papers: ["P2"] },
  ]);
  assert.deepEqual(linkRows(analysis).map((r) => [r.paper, r.relation, r.concepts]), [
    ["P2", "states limitation about", ["Cost"]],
    ["P2", "uses method", ["Probing"]],
    ["P10", "uses method", ["Probing"]],
  ]);
});
