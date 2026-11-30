import assert from "node:assert/strict";
import { test } from "node:test";
import { buildGraph, neighbours, settle } from "./graph.ts";
import { chatFiles } from "./files.ts";
import { paperHeading, type GapAnalysis } from "./gap-view.ts";

const analysis: GapAnalysis = {
  ranking: [],
  papers: [
    { id: "P1", title: "Paper one", read_by: "pdf", chars: 1, sections: [], error: "" },
    { id: "P2", title: "Paper two", read_by: "pdf", chars: 1, sections: [], error: "" },
  ],
  edges: [
    { paper: "P1", relation: "uses method", concept: "RAG", facet: "method", via: "" },
    { paper: "P1", relation: "addresses", concept: "RAG", facet: "method", via: "" },
    { paper: "P2", relation: "uses method", concept: "RAG", facet: "method", via: "" },
    { paper: "P2", relation: "evaluated on", concept: "QA", facet: "setting", via: "" },
  ],
  concepts: { issue: { Latency: ["P2"] }, addressed: { Latency: ["P1"] } },
};

test("papers and concepts are neurons, one link per paper and concept with all its relations", () => {
  const g = buildGraph(analysis);
  assert.deepEqual(g.nodes.map((n) => n.id).sort(), ["P1", "P2", "issue:Latency", "method:RAG", "setting:QA"]);
  assert.equal(g.links.length, 4);
  assert.deepEqual(g.links.find((l) => l.source === "P1")?.relations, ["uses method", "addresses"]);
  assert.equal(g.nodes.find((n) => n.id === "method:RAG")?.degree, 2);
  assert.deepEqual([...neighbours(g, "P2")].sort(), ["issue:Latency", "method:RAG", "setting:QA"]);
});

test("the layout is the same every time and stays finite", () => {
  const a = settle(buildGraph(analysis));
  const b = settle(buildGraph(analysis));
  assert.deepEqual(a.nodes.map((n) => [n.x, n.y]), b.nodes.map((n) => [n.x, n.y]));
  assert.ok(a.nodes.every((n) => Number.isFinite(n.x) && Number.isFinite(n.y)));
});

test("the heading is the paper's title", () => {
  assert.equal(paperHeading([]), null);
  assert.deepEqual(paperHeading([{ title: "A" }, { title: "B" }]), { title: "A", others: 1 });
});

test("the side panel lists uploads and the files the system wrote", () => {
  const { uploads, generated } = chatFiles([
    { id: "u", role: "user", text: "", attachments: [{ id: "a", name: "paper.pdf", text: "x", readBy: "pdf" }] },
    {
      id: "r", role: "assistant", text: "", report: "# R",
      summaries: [{ id: "P1", title: "One", origin: "o", read_by: "pdf", summary: "s1" },
        { id: "P2", title: "Two", origin: "o", read_by: "pdf", summary: "s2" }],
    },
  ]);
  assert.deepEqual(uploads.map((f) => f.name), ["paper.pdf"]);
  assert.deepEqual(generated.map((f) => f.name), ["P1-one.md", "P2-two.md", "tom-tat-cac-bai.md", "bao-cao-khoang-trong.md"]);
});
