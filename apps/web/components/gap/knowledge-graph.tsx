"use client";
// The knowledge links as a graph of neurons (T302), after Obsidian's graph view: papers and concepts are nodes, their
// links the edges. A node can be dragged; hovering lights up its neighbours; clicking opens what it is and what it
// links to, and each of those can be clicked in turn. The background pans, the wheel zooms.
import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Maximize2, X } from "lucide-react";
import { facetLabels, relationLabels, type GapAnalysis } from "@/lib/gap-view";
import { bounds, buildGraph, neighbours, step, type Graph, type GraphNode } from "@/lib/graph";

const facetClass: Record<string, string> = { method: "kg-method", setting: "kg-setting", issue: "kg-issue" };

function radius(n: GraphNode): number {
  return (n.kind === "paper" ? 9 : 6) + Math.min(10, Math.sqrt(n.degree) * 2);
}

type View = { x: number; y: number; width: number; height: number };

export function KnowledgeGraph({ analysis }: { analysis: GapAnalysis }) {
  const graph = useMemo<Graph>(() => buildGraph(analysis), [analysis]);
  const [, redraw] = useState(0);
  const [view, setView] = useState<View>(() => bounds(graph));
  const [hover, setHover] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const alpha = useRef(1);
  const frame = useRef(0);
  const drag = useRef<{ kind: "node"; id: string; moved: boolean } | { kind: "pan"; x: number; y: number; view: View } | null>(null);
  const fitted = useRef(false);

  // the simulation runs while it has heat; a drag heats it again
  function run() {
    if (frame.current) return;
    const tick = () => {
      step(graph, alpha.current);
      alpha.current *= 0.97;
      redraw((n) => n + 1);
      if (alpha.current > 0.01 || drag.current?.kind === "node") {
        frame.current = requestAnimationFrame(tick);
      } else {
        frame.current = 0;
        if (!fitted.current) { fitted.current = true; setView(bounds(graph)); }
      }
    };
    frame.current = requestAnimationFrame(tick);
  }

  useEffect(() => {
    alpha.current = 1;
    fitted.current = false;
    run();
    return () => { cancelAnimationFrame(frame.current); frame.current = 0; };
  }, [graph]);

  // the wheel zooms the graph, not the page: React's wheel listener is passive and cannot stop the page scrolling
  const viewRef = useRef(view);
  viewRef.current = view;
  useEffect(() => {
    const element = svg.current;
    if (!element) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const factor = event.deltaY > 0 ? 1.12 : 1 / 1.12;
      const p = toGraph(event, viewRef.current);
      setView((v) => {
        const width = Math.min(8000, Math.max(80, v.width * factor));
        const k = width / v.width;
        return { x: p.x - (p.x - v.x) * k, y: p.y - (p.y - v.y) * k, width, height: v.height * k };
      });
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, [graph.nodes.length]);

  const byId = useMemo(() => new Map(graph.nodes.map((n) => [n.id, n])), [graph]);
  const focus = hover ?? selected;
  const near = useMemo(() => (focus ? neighbours(graph, focus) : null), [graph, focus]);

  /** A point of the screen in graph coordinates. */
  function toGraph(event: { clientX: number; clientY: number }, v: View = view): { x: number; y: number } {
    const box = svg.current!.getBoundingClientRect();
    const scale = Math.max(v.width / box.width, v.height / box.height);
    const cx = v.x + v.width / 2;
    const cy = v.y + v.height / 2;
    return { x: cx + (event.clientX - box.left - box.width / 2) * scale, y: cy + (event.clientY - box.top - box.height / 2) * scale };
  }

  function down(event: ReactPointerEvent<SVGSVGElement>) {
    const id = (event.target as Element).closest("[data-node]")?.getAttribute("data-node");
    event.currentTarget.setPointerCapture(event.pointerId);
    if (id) {
      const n = byId.get(id);
      if (n) n.fixed = true;
      drag.current = { kind: "node", id, moved: false };
      alpha.current = Math.max(alpha.current, 0.3);
      run();
    } else {
      drag.current = { kind: "pan", x: event.clientX, y: event.clientY, view };
    }
  }

  function move(event: ReactPointerEvent<SVGSVGElement>) {
    const d = drag.current;
    if (!d) return;
    if (d.kind === "node") {
      const n = byId.get(d.id);
      if (!n) return;
      const p = toGraph(event);
      n.x = p.x; n.y = p.y;
      d.moved = true;
      alpha.current = Math.max(alpha.current, 0.3);
    } else {
      const box = svg.current!.getBoundingClientRect();
      const scale = Math.max(d.view.width / box.width, d.view.height / box.height);
      setView({ ...d.view, x: d.view.x - (event.clientX - d.x) * scale, y: d.view.y - (event.clientY - d.y) * scale });
    }
  }

  function up() {
    const d = drag.current;
    drag.current = null;
    if (d?.kind !== "node") return;
    const n = byId.get(d.id);
    if (n) n.fixed = false;
    if (!d.moved) setSelected((s) => (s === d.id ? null : d.id));
  }

  if (!graph.nodes.length) {
    return <p className="py-6 text-center text-sm text-muted-foreground">Không có liên kết tri thức nào.</p>;
  }
  const chosen = selected ? byId.get(selected) : undefined;
  const dim = (id: string) => !!focus && id !== focus && !near?.has(id);

  return (
    <div className="kg">
      <div className="kg-legend">
        <span><i className="kg-dot kg-paper" />Bài báo</span>
        {["method", "setting", "issue"].map((f) => <span key={f}><i className={`kg-dot ${facetClass[f]}`} />{facetLabels[f]}</span>)}
        <button type="button" className="gap-action ml-auto" onClick={() => setView(bounds(graph))}>
          <Maximize2 className="size-3.5" /> Vừa khung
        </button>
      </div>
      <div className="kg-stage">
        <svg ref={svg} role="img" aria-label="Đồ thị liên kết tri thức"
          viewBox={`${view.x} ${view.y} ${view.width} ${view.height}`}
          onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
          <g>
            {graph.links.map((l) => {
              const a = byId.get(l.source)!;
              const b = byId.get(l.target)!;
              const lit = !!focus && (l.source === focus || l.target === focus);
              return (
                <line key={`${l.source}-${l.target}`} x1={a.x} y1={a.y} x2={b.x} y2={b.y}
                  className={`kg-link ${lit ? "kg-lit" : ""} ${focus && !lit ? "kg-dim" : ""}`} />
              );
            })}
          </g>
          <g>
            {graph.nodes.map((n) => (
              <g key={n.id} data-node={n.id} transform={`translate(${n.x} ${n.y})`}
                className={`kg-node ${dim(n.id) ? "kg-dim" : ""} ${selected === n.id ? "kg-selected" : ""}`}
                onPointerEnter={() => setHover(n.id)} onPointerLeave={() => setHover(null)}
                role="button" tabIndex={0} aria-label={n.kind === "paper" ? `${n.id}: ${n.title}` : n.label}
                onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); setSelected(n.id); } }}>
                <circle r={radius(n)} className={n.kind === "paper" ? "kg-paper" : facetClass[n.facet] ?? "kg-other"} />
                <text y={radius(n) + 11} textAnchor="middle" className="kg-label">
                  {n.label.length > 28 ? `${n.label.slice(0, 27)}…` : n.label}
                </text>
              </g>
            ))}
          </g>
        </svg>
        {chosen && <NodeCard graph={graph} node={chosen} byId={byId} onPick={setSelected} />}
      </div>
      <p className="mt-1 text-xs text-muted-foreground">Kéo một nút để di chuyển, kéo nền để dời, cuộn để phóng to; bấm một nút để xem liên kết.</p>
    </div>
  );
}

/** What a clicked node is and what it links to; each neighbour opens in turn. */
function NodeCard({ graph, node, byId, onPick }: {
  graph: Graph; node: GraphNode; byId: Map<string, GraphNode>; onPick: (id: string | null) => void;
}) {
  const links = graph.links.filter((l) => l.source === node.id || l.target === node.id);
  return (
    <aside className="kg-card" aria-label="Chi tiết nút">
      <div className="flex items-start gap-2">
        <span className="min-w-0 flex-1">
          <span className="block text-xs text-muted-foreground">
            {node.kind === "paper" ? `Bài báo ${node.id}` : facetLabels[node.facet] ?? node.facet}
          </span>
          <span className="block text-sm font-semibold leading-snug">{node.kind === "paper" ? node.title : node.label}</span>
        </span>
        <button type="button" className="rounded-md p-1 text-muted-foreground hover:bg-secondary" aria-label="Đóng"
          onClick={() => onPick(null)}><X className="size-3.5" /></button>
      </div>
      <p className="mt-2 text-xs text-muted-foreground">{links.length} liên kết</p>
      <ul className="mt-1 max-h-56 space-y-1 overflow-y-auto">
        {links.map((l) => {
          const other = byId.get(l.source === node.id ? l.target : l.source)!;
          return (
            <li key={other.id}>
              <button type="button" className="kg-neighbour" onClick={() => onPick(other.id)}>
                <i className={`kg-dot ${other.kind === "paper" ? "kg-paper" : facetClass[other.facet] ?? "kg-other"}`} />
                <span className="min-w-0 flex-1 truncate" title={other.title}>
                  {other.kind === "paper" ? `${other.id} · ${other.title}` : other.label}
                </span>
              </button>
              {!!l.relations.length && (
                <span className="ml-5 block text-xs text-muted-foreground">
                  {l.relations.map((r) => relationLabels[r] ?? r).join(", ")}
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </aside>
  );
}
