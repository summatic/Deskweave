import {
  Background,
  Controls,
  type Edge,
  Handle,
  MarkerType,
  type Node,
  type NodeProps,
  Position,
  ReactFlow,
  useReactFlow,
  useViewportStore,
} from "@xyflow/react";
import { useEffect, useState } from "react";
import { canConnect, type Drawn } from "./model.ts";
import { StateName } from "../state.tsx";
import type { State } from "../states.ts";
import "@xyflow/react/dist/base.css";

type Card = Node<{ name: string; who: string; review: boolean; phase?: State }, "card">;

interface GraphProps<N extends Drawn> {
  nodes: N[];
  selected: string;
  /** Who does the node's work, as shown on it. */
  who(node: N): string;
  /** Whether the person approves the result first. Without it, what the node itself says. */
  reviewed?(node: N): boolean;
  /** Set for a run. */
  phase?(node: N): State;
  onSelect(id: string): void;
  /** Left out for a run, which cannot be edited. */
  edit?: {
    move(moved: Map<string, { x: number; y: number }>): void;
    /** Left out where a link that cannot be made is not worth a word. */
    canConnect?(from: string, to: string): boolean;
    connect(from: string, to: string): void;
    disconnect(edges: { from: string; to: string }[]): void;
    remove(ids: string[]): void;
  };
}

function CardNode({ data, isConnectable }: NodeProps<Card>) {
  return (
    <div className="flow-node" data-state={data.phase}>
      <Handle type="target" position={Position.Top} isConnectable={isConnectable} />
      <strong>{data.name}</strong>
      <span>{data.who}</span>
      {data.review && <span>승인 필요</span>}
      {data.phase && <StateName state={data.phase} />}
      <Handle type="source" position={Position.Bottom} isConnectable={isConnectable} />
    </div>
  );
}

const NODE_TYPES = { card: CardNode };

/** `padding` is in pixels, enough for the handles on the outer cards. */
const FIT = { maxZoom: 1, padding: 24 };

const LABELS = {
  "controls.ariaLabel": "그래프 보기",
  "controls.zoomIn.ariaLabel": "크게",
  "controls.zoomOut.ariaLabel": "작게",
  "controls.fitView.ariaLabel": "모두 보이게",
};

/** Shows the whole graph again when its area changes size, as when a question opens above it. */
function Refit() {
  const { fitView } = useReactFlow();
  const width = useViewportStore((store) => store.width);
  const height = useViewportStore((store) => store.height);
  useEffect(() => void fitView(FIT), [width, height]);
  return null;
}

/** The workflow drawn as connected cards. The library keeps sizes and selection, the caller the rest. */
export function Graph<N extends Drawn>({ nodes, selected, who, reviewed = (node) => node.review ?? false, phase, onSelect, edit }: GraphProps<N>) {
  const [cards, setCards] = useState<Card[]>([]);
  const [edges, setEdges] = useState<Edge[]>([]);
  // What the cards show, so that a poll without news does not redraw them.
  const shown = JSON.stringify(nodes.map((node) => [node, who(node), reviewed(node), phase?.(node)]));

  useEffect(() => {
    setCards((old) => {
      const known = new Map(old.map((card) => [card.id, card]));
      return nodes.map((node) => ({
        ...known.get(node.id),
        id: node.id,
        type: "card",
        position: { x: node.x, y: node.y },
        selected: node.id === selected,
        ariaLabel: node.name,
        data: { name: node.name, who: who(node), review: reviewed(node), phase: phase?.(node) },
      }));
    });
    setEdges((old) => {
      const known = new Map(old.map((edge) => [edge.id, edge]));
      return nodes.flatMap((node) =>
        node.after.map((from) => ({
          ...known.get(`${from}-${node.id}`),
          id: `${from}-${node.id}`,
          source: from,
          target: node.id,
          markerEnd: { type: MarkerType.ArrowClosed, color: "var(--muted)" },
          animated: phase?.(node) === "running",
        })),
      );
    });
  }, [shown, selected]);

  return (
    <ReactFlow
      nodes={cards}
      edges={edges}
      nodeTypes={NODE_TYPES}
      onNodesChange={(changes) => setCards((old) => changes.applyTo(old))}
      onEdgesChange={(changes) => setEdges((old) => changes.applyTo(old))}
      onNodeClick={(_, card) => onSelect(card.id)}
      onPaneClick={() => onSelect("")}
      onNodeDragStop={(_, __, dragged) => edit?.move(new Map(dragged.map((card) => [card.id, card.position])))}
      onConnect={({ source, target }) => edit?.connect(source, target)}
      isValidConnection={({ source, target }) => (edit?.canConnect ? edit.canConnect(source, target) : canConnect(nodes, source, target))}
      onDelete={({ nodes: gone, edges: cut }) => {
        if (gone.length > 0) edit?.remove(gone.map((card) => card.id));
        else edit?.disconnect(cut.map((edge) => ({ from: edge.source, to: edge.target })));
      }}
      nodesDraggable={edit !== undefined}
      nodesConnectable={edit !== undefined}
      edgesFocusable={edit !== undefined}
      deleteKeyCode={edit ? ["Backspace", "Delete"] : null}
      fitView
      fitViewOptions={FIT}
      ariaLabelConfig={LABELS}
      minZoom={0.3}
      maxZoom={1.5}
    >
      <Background color="var(--line)" />
      <Controls showInteractive={false} fitViewOptions={FIT} />
      <Refit />
    </ReactFlow>
  );
}
