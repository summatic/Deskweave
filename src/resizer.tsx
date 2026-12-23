import type { KeyboardEvent, PointerEvent } from "react";

interface ResizerProps {
  label: string;
  size: number;
  onResize(size: number): void;
}

const STEP = 24;

/** The upper edge of a part at the bottom of the window. Dragging it up makes the part higher. */
export function Resizer({ label, size, onResize }: ResizerProps) {
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    const handle = event.currentTarget;
    const start = event.clientY;
    handle.setPointerCapture(event.pointerId);
    handle.onpointermove = (move) => onResize(size + start - move.clientY);
    handle.onlostpointercapture = () => {
      handle.onpointermove = null;
    };
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "ArrowUp") onResize(size + STEP);
    else if (event.key === "ArrowDown") onResize(size - STEP);
    else return;
    event.preventDefault();
  };
  return (
    <div
      className="resizer"
      role="separator"
      aria-label={label}
      aria-orientation="horizontal"
      aria-valuenow={size}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}
