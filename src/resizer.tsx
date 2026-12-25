import type { KeyboardEvent, PointerEvent } from "react";

interface ResizerProps {
  /** The edge of the part that is dragged. */
  edge?: "top" | "left";
  label: string;
  size: number;
  onResize(size: number): void;
  /** Goes back to the usual size. */
  onReset(): void;
}

const STEP = 24;

/** An edge of a part of the window. Dragging it outwards makes the part larger. */
export function Resizer({ edge = "top", label, size, onResize, onReset }: ResizerProps) {
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    const handle = event.currentTarget;
    const position = (event: { clientX: number; clientY: number }) => (edge === "top" ? event.clientY : event.clientX);
    const start = position(event);
    handle.setPointerCapture(event.pointerId);
    handle.onpointermove = (move) => onResize(size + start - position(move));
    handle.onlostpointercapture = () => {
      handle.onpointermove = null;
    };
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === (edge === "top" ? "ArrowUp" : "ArrowLeft")) onResize(size + STEP);
    else if (event.key === (edge === "top" ? "ArrowDown" : "ArrowRight")) onResize(size - STEP);
    else return;
    event.preventDefault();
  };
  return (
    <div
      className="resizer"
      data-edge={edge}
      role="separator"
      aria-label={label}
      aria-orientation={edge === "top" ? "horizontal" : "vertical"}
      aria-valuenow={size}
      title="두 번 누르면 기본 크기로"
      tabIndex={0}
      onDoubleClick={onReset}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}
