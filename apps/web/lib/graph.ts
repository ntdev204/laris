// The knowledge links of a research-gap analysis as a graph of neurons (T302): every paper and every concept is a
// node, every link between them an edge, laid out by a small force simulation as Obsidian's graph view does.
import type { GapAnalysis } from "./gap-view.ts";

export type GraphNode = {
  id: string; kind: "paper" | "concept"; label: string; title: string; facet: string;
  x: number; y: number; vx: number; vy: number; degree: number; fixed?: boolean;
};
export type GraphLink = { source: string; target: string; relations: string[] };
export type Graph = { nodes: GraphNode[]; links: GraphLink[] };

const FACETS = ["method", "setting", "issue"];

/** The node id of a concept: facets keep two concepts of the same name apart. */
export function conceptId(facet: string, concept: string): string {
  return `${facet}:${concept}`;
}

/** Papers and concepts as nodes on a circle (no randomness: the same analysis gives the same picture), one link per
 * paper and concept with every relation between them. */
export function buildGraph(analysis: GapAnalysis): Graph {
  const nodes = new Map<string, GraphNode>();
  const add = (id: string, kind: GraphNode["kind"], label: string, title: string, facet: string) => {
    if (!nodes.has(id)) nodes.set(id, { id, kind, label, title, facet, x: 0, y: 0, vx: 0, vy: 0, degree: 0 });
  };
  for (const p of analysis.papers ?? []) add(p.id, "paper", p.id, p.title, "");
  const links = new Map<string, GraphLink>();
  for (const e of analysis.edges ?? []) {
    add(e.paper, "paper", e.paper, e.paper, "");
    const target = conceptId(e.facet, e.concept);
    add(target, "concept", e.concept, e.concept, e.facet);
    const key = `${e.paper}\u0000${target}`;
    const link = links.get(key) ?? { source: e.paper, target, relations: [] };
    if (!link.relations.includes(e.relation)) link.relations.push(e.relation);
    links.set(key, link);
  }
  // concepts the map names without a link still show, beside the papers that name them; `addressed` repeats issues
  for (const [facet, concepts] of Object.entries(analysis.concepts ?? {})) {
    if (!FACETS.includes(facet)) continue;
    for (const [concept, papers] of Object.entries(concepts)) {
      const target = conceptId(facet, concept);
      add(target, "concept", concept, concept, facet);
      for (const paper of papers) {
        const key = `${paper}\u0000${target}`;
        if (!links.has(key) && nodes.has(paper)) links.set(key, { source: paper, target, relations: [] });
      }
    }
  }
  for (const l of links.values()) {
    nodes.get(l.source)!.degree += 1;
    nodes.get(l.target)!.degree += 1;
  }
  const list = [...nodes.values()];
  const radius = 40 + 12 * Math.sqrt(list.length);
  list.forEach((n, i) => {
    const angle = (2 * Math.PI * i) / Math.max(1, list.length) + (n.kind === "paper" ? 0 : 0.5);
    const r = n.kind === "paper" ? radius * 0.5 : radius;
    n.x = r * Math.cos(angle);
    n.y = r * Math.sin(angle);
  });
  return { nodes: list, links: [...links.values()] };
}

/** The nodes one link away from `id`. */
export function neighbours(graph: Graph, id: string): Set<string> {
  const out = new Set<string>();
  for (const l of graph.links) {
    if (l.source === id) out.add(l.target);
    if (l.target === id) out.add(l.source);
  }
  return out;
}

/** One step of the simulation: nodes repel, links pull to a rest length, a weak pull keeps the graph centred. Moves
 * the nodes in place and returns how much they moved. */
export function step(graph: Graph, alpha: number): number {
  const { nodes, links } = graph;
  const byId = new Map(nodes.map((n) => [n.id, n]));
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
      const b = nodes[j];
      let dx = b.x - a.x;
      let dy = b.y - a.y;
      let d2 = dx * dx + dy * dy;
      if (d2 < 1e-6) { dx = (i - j) * 0.01; dy = 0.01; d2 = dx * dx + dy * dy; }
      const force = (6000 * alpha) / Math.max(d2, 100);
      const d = Math.sqrt(d2);
      const fx = (dx / d) * force;
      const fy = (dy / d) * force;
      a.vx -= fx; a.vy -= fy;
      b.vx += fx; b.vy += fy;
    }
  }
  for (const l of links) {
    const a = byId.get(l.source);
    const b = byId.get(l.target);
    if (!a || !b) continue;
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const d = Math.sqrt(dx * dx + dy * dy) || 1;
    const pull = ((d - 110) / d) * 0.05 * alpha;
    a.vx += dx * pull; a.vy += dy * pull;
    b.vx -= dx * pull; b.vy -= dy * pull;
  }
  let moved = 0;
  for (const n of nodes) {
    n.vx -= n.x * 0.004 * alpha;
    n.vy -= n.y * 0.004 * alpha;
    if (n.fixed) { n.vx = 0; n.vy = 0; continue; }
    n.vx *= 0.6;
    n.vy *= 0.6;
    n.x += n.vx;
    n.y += n.vy;
    moved += Math.abs(n.vx) + Math.abs(n.vy);
  }
  return moved;
}

/** Runs the simulation until it settles or `steps` run out. */
export function settle(graph: Graph, steps = 300): Graph {
  let alpha = 1;
  for (let i = 0; i < steps && alpha > 0.005; i++) {
    step(graph, alpha);
    alpha *= 0.98;
  }
  return graph;
}

/** The smallest box holding every node, with a margin. */
export function bounds(graph: Graph, margin = 40): { x: number; y: number; width: number; height: number } {
  if (!graph.nodes.length) return { x: -100, y: -100, width: 200, height: 200 };
  const xs = graph.nodes.map((n) => n.x);
  const ys = graph.nodes.map((n) => n.y);
  const x = Math.min(...xs) - margin;
  const y = Math.min(...ys) - margin;
  return { x, y, width: Math.max(...xs) + margin - x, height: Math.max(...ys) + margin - y };
}
