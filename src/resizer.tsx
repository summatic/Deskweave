import type { KeyboardEvent, PointerEvent } from "react";

interface ResizerProps {
  /** The edge of the part that is dragged. */
  edge: "top" | "left" | "right";
  label: string;
  size: number;
  onResize(size: number): void;
  /** Goes back to the usual size. */
  onReset(): void;
}

const STEP = 24;

/** Of the part on the screen, which can be smaller than it was dragged to when the window has no room. */
function sizeOf(handle: HTMLElement, upright: boolean): number {
  const { width, height } = handle.parentElement!.getBoundingClientRect();
  return upright ? width : height;
}

/** An edge of a part of the window. Dragging it outwards makes the part larger. */
export function Resizer({ edge, label, size, onResize, onReset }: ResizerProps) {
  const upright = edge !== "top";
  const outwards = edge === "right" ? 1 : -1;
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    const handle = event.currentTarget;
    const position = (event: { clientX: number; clientY: number }) => (upright ? event.clientX : event.clientY);
    const start = position(event);
    const size = sizeOf(handle, upright);
    handle.setPointerCapture(event.pointerId);
    handle.onpointermove = (move) => onResize(size + outwards * (position(move) - start));
    handle.onlostpointercapture = () => {
      handle.onpointermove = null;
    };
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const by = [upright ? "ArrowLeft" : "ArrowUp", upright ? "ArrowRight" : "ArrowDown"].indexOf(event.key);
    if (by < 0) return;
    onResize(sizeOf(event.currentTarget, upright) + outwards * (by === 0 ? -STEP : STEP));
    event.preventDefault();
  };
  return (
    <div
      className="resizer"
      data-edge={edge}
      role="separator"
      aria-label={label}
      aria-orientation={upright ? "vertical" : "horizontal"}
      aria-valuenow={size}
      title="두 번 누르면 기본 크기로"
      tabIndex={0}
      onDoubleClick={onReset}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}
