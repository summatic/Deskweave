import { invoke } from "@tauri-apps/api/core";
import { type PointerEvent, useEffect, useRef, useState } from "react";
import { HangulInput } from "../hangul-input.ts";
import { deviceKey, fit, type Input, InputQueue, pictureSize, readPicture, WheelFinger } from "./model.ts";

/** After this long without a wheel event the finger is lifted. */
const WHEEL_REST_MS = 120;
const RESIZE_REST_MS = 200;
const RETRY_MS = 1000;

function sendInput(input: Input): Promise<void> {
  const { kind, ...rest } = input;
  switch (input.kind) {
    case "touch":
      return invoke("device_touch", { x: input.x, y: input.y, down: input.down });
    default:
      return invoke(`device_${kind}`, rest);
  }
}

interface ScreenProps {
  size: [number, number];
  visible: boolean;
  busy: boolean;
  notify(message: string): void;
}

/** The device's screen. It takes the mouse, the wheel and the keyboard. */
export function Screen({ size, visible, busy, notify }: ScreenProps) {
  const [width, height] = size;
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const [shown, setShown] = useState<[number, number]>([0, 0]);
  const [syllable, setSyllable] = useState("");
  const [queue] = useState(
    () =>
      new InputQueue(async (input) => {
        try {
          await sendInput(input);
        } catch (error) {
          notify(String(error));
        }
      }),
  );

  useEffect(() => {
    let timer: number | undefined;
    const measure = () => {
      const { clientWidth, clientHeight } = box.current!;
      // A hidden tab has no size.
      if (clientWidth > 0) setShown(fit([width, height], clientWidth, clientHeight));
    };
    const observer = new ResizeObserver(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(measure, RESIZE_REST_MS);
    });
    measure();
    observer.observe(box.current!);
    return () => {
      window.clearTimeout(timer);
      observer.disconnect();
    };
  }, [width, height]);

  const [shownWidth, shownHeight] = shown;
  useEffect(() => {
    if (!visible || shownWidth === 0) return;
    let current = true;
    const [width_, height_] = pictureSize([width, height], [shownWidth, shownHeight], window.devicePixelRatio);
    const draw = async () => {
      const context = canvas.current!.getContext("2d", { alpha: false })!;
      let after = 0;
      while (current) {
        try {
          const bytes = await invoke<ArrayBuffer>("device_picture", { after, width: width_, height: height_ });
          const picture = readPicture(bytes);
          if (!current) return;
          if (!picture) continue;
          after = picture.number;
          const { canvas } = context;
          // Setting the size clears the canvas, also to the same one.
          if (canvas.width !== picture.width) canvas.width = picture.width;
          if (canvas.height !== picture.height) canvas.height = picture.height;
          context.putImageData(new ImageData(picture.pixels, picture.width, picture.height), 0, 0);
        } catch {
          // The pane tells when the device went off.
          await new Promise((resolve) => window.setTimeout(resolve, RETRY_MS));
        }
        // Waits while the window is hidden.
        await new Promise(requestAnimationFrame);
      }
    };
    void draw();
    return () => {
      current = false;
    };
  }, [visible, width, height, shownWidth, shownHeight]);

  const place = (event: { clientX: number; clientY: number }) => {
    const { left, top, width, height } = canvas.current!.getBoundingClientRect();
    return { x: (event.clientX - left) / width, y: (event.clientY - top) / height };
  };

  useEffect(() => {
    const element = canvas.current!;
    const finger = new WheelFinger((input) => queue.push(input));
    let timer: number | undefined;
    const lift = () => finger.end();
    // React listens to the wheel passively, so the page could scroll too.
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const { x, y } = place(event);
      const { width, height } = element.getBoundingClientRect();
      finger.scroll(x, y, event.deltaX / width, event.deltaY / height);
      window.clearTimeout(timer);
      timer = window.setTimeout(lift, WHEEL_REST_MS);
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.clearTimeout(timer);
      lift();
      element.removeEventListener("wheel", onWheel);
    };
  }, [queue]);

  useEffect(() => {
    const text = field.current!;
    const send = (text: string) => text && queue.push({ kind: "text", text });
    // On the box, so that it hears everything before the field.
    const hangul = new HangulInput(box.current!, { send, preview: setSyllable, enabled: () => true });
    const listeners = new AbortController();
    const listen = <Kind extends keyof HTMLElementEventMap>(kind: Kind, act: (event: HTMLElementEventMap[Kind]) => void) =>
      text.addEventListener(kind, act as EventListener, { signal: listeners.signal });
    listen("keydown", (event) => {
      if (event.isComposing || event.keyCode === 229 || event.metaKey || event.ctrlKey) return;
      const key = deviceKey(event.key);
      if (!key) return;
      event.preventDefault();
      event.stopPropagation();
      queue.push({ kind: "key", key });
    });
    // What HangulInput does not hold back.
    listen("input", (event) => {
      const { isComposing, inputType, data } = event as InputEvent;
      if (!isComposing && inputType === "insertText") send(data ?? "");
    });
    listen("compositionend", (event) => send(event.data));
    listen("paste", (event) => {
      event.preventDefault();
      send(event.clipboardData?.getData("text/plain") ?? "");
    });
    listen("blur", () => (text.value = ""));
    return () => {
      hangul.flush();
      listeners.abort();
    };
  }, [queue]);

  const touch = (event: PointerEvent, down: boolean, moved = false) =>
    queue.push({ kind: "touch", ...place(event), down, moved });
  const isHeld = (event: PointerEvent) => event.currentTarget.hasPointerCapture(event.pointerId);

  return (
    <div className="device-box" ref={box}>
      <canvas
        ref={canvas}
        aria-label="가상 기기 화면"
        style={{ width: shownWidth, height: shownHeight }}
        onMouseDown={(event) => {
          // Otherwise the click would take the focus from the field again.
          event.preventDefault();
          field.current!.focus();
        }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          touch(event, true);
        }}
        onPointerMove={(event) => isHeld(event) && touch(event, true, true)}
        onLostPointerCapture={(event) => touch(event, false)}
      />
      <textarea ref={field} aria-label="가상 기기에 입력" autoCapitalize="off" autoCorrect="off" spellCheck={false} />
      {syllable && <span className="device-syllable">{syllable}</span>}
      {busy && <p className="device-busy">앱이 카카오톡을 조작하고 있습니다. 끝날 때까지 누를 수 없습니다.</p>}
    </div>
  );
}
