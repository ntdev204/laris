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
