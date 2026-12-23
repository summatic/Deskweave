import { Channel, invoke } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { asPaste, trimSelection } from "./copy.ts";
import { HangulInput } from "./hangul-input.ts";
import { WheelLines } from "./wheel.ts";

type HerdrEvent =
  | { type: "terminal.frame"; bytes: string }
  | { type: "terminal.closed"; reason: string };

type TerminalCommand =
  | { type: "terminal.input"; text: string }
  | { type: "terminal.resize"; cols: number; rows: number }
  | {
      type: "terminal.scroll";
      direction: "up" | "down";
      lines: number;
      column: number;
      row: number;
    };

export interface SpaceInfo {
  id: string;
  title: string;
  root: string;
}

export interface TerminalViewOptions {
  hangulFix(): boolean;
  onSend(text: string): void;
  onClosed(reason: string): void;
  onError(message: string): void;
}

/** A view of one Herdr terminal. Herdr keeps the scrollback, so xterm only draws the screen. */
export class TerminalView {
  private term = new Terminal({
    scrollback: 0,
    fontFamily: 'Menlo, "Apple SD Gothic Neo", "Noto Sans Mono CJK KR", monospace',
    fontSize: 13,
    theme: { background: "#14181f" },
  });
  private fit = new FitAddon();
  private wheel = new WheelLines();
  private previewElement = document.createElement("div");
  private connected = false;
  private queue: Promise<unknown> = Promise.resolve();
  private host: HTMLElement;
  private options: TerminalViewOptions;

  constructor(host: HTMLElement, options: TerminalViewOptions) {
    this.host = host;
    this.options = options;
    this.term.loadAddon(this.fit);
    this.term.open(host);
    this.fit.fit();
    this.previewElement.className = "hangul-preview";
    this.previewElement.hidden = true;
    this.screen.append(this.previewElement);

    new HangulInput(host, {
      enabled: options.hangulFix,
      send: (text) => this.input(text),
      preview: (text) => this.preview(text),
    });
    this.term.onData((text) => this.input(text));
    this.term.onResize(({ cols, rows }) => this.send({ type: "terminal.resize", cols, rows }));
    this.term.attachCustomWheelEventHandler((event) => this.onWheel(event));
    host.addEventListener("paste", (event) => this.onPaste(event), true);
    host.addEventListener("copy", (event) => this.onCopy(event), true);

    let pending = 0;
    new ResizeObserver(() => {
      cancelAnimationFrame(pending);
      pending = requestAnimationFrame(() => this.fit.fit());
    }).observe(host);
  }

  async connect(): Promise<SpaceInfo> {
    const events = new Channel<string>();
    events.onmessage = (line) => this.onEvent(JSON.parse(line) as HerdrEvent);
    const { cols, rows } = this.term;
    const info = await invoke<SpaceInfo>("open_terminal", { cols, rows, onEvent: events });
    this.connected = true;
    if (this.term.cols !== cols || this.term.rows !== rows) {
      this.send({ type: "terminal.resize", cols: this.term.cols, rows: this.term.rows });
    }
    this.term.focus();
    return info;
  }

  focus(): void {
    this.term.focus();
  }

  private get screen(): HTMLElement {
    return this.host.querySelector<HTMLElement>(".xterm-screen")!;
  }

  private onEvent(event: HerdrEvent): void {
    if (event.type === "terminal.closed") {
      this.connected = false;
      this.options.onClosed(event.reason);
      return;
    }
    this.term.write(Uint8Array.from(atob(event.bytes), (char) => char.charCodeAt(0)));
  }

  private input(text: string): void {
    this.options.onSend(text);
    this.send({ type: "terminal.input", text });
  }

  /** One call at a time, so that keystrokes cannot overtake each other. */
  private send(command: TerminalCommand): void {
    if (!this.connected) return;
    this.queue = this.queue
      .then(() => invoke("send_terminal", { command }))
      .catch((error) => this.options.onError(String(error)));
  }

  private onWheel(event: WheelEvent): boolean {
    event.preventDefault();
    const box = this.screen.getBoundingClientRect();
    const cellHeight = box.height / this.term.rows;
    const cellWidth = box.width / this.term.cols;
    const lines = this.wheel.add(event.deltaY, event.deltaMode, cellHeight, this.term.rows);
    if (lines !== 0) {
      const cell = (offset: number, size: number, count: number) =>
        Math.min(count - 1, Math.max(0, Math.floor(offset / size)));
      this.send({
        type: "terminal.scroll",
        direction: lines < 0 ? "up" : "down",
        lines: Math.abs(lines),
        column: cell(event.clientX - box.left, cellWidth, this.term.cols),
        row: cell(event.clientY - box.top, cellHeight, this.term.rows),
      });
    }
    return false;
  }

  private onPaste(event: ClipboardEvent): void {
    const text = event.clipboardData?.getData("text/plain");
    event.preventDefault();
    event.stopPropagation();
    if (text) this.input(asPaste(text));
  }

  private onCopy(event: ClipboardEvent): void {
    if (!this.term.hasSelection()) return;
    event.clipboardData?.setData("text/plain", trimSelection(this.term.getSelection()));
    event.preventDefault();
    event.stopPropagation();
  }

  private preview(text: string): void {
    this.previewElement.hidden = text === "";
    this.previewElement.textContent = text;
    const { cursorX, cursorY } = this.term.buffer.active;
    const box = this.screen.getBoundingClientRect();
    const cellHeight = box.height / this.term.rows;
    Object.assign(this.previewElement.style, {
      left: `${(cursorX * box.width) / this.term.cols}px`,
      top: `${cursorY * cellHeight}px`,
      lineHeight: `${cellHeight}px`,
      fontFamily: this.term.options.fontFamily,
      fontSize: `${this.term.options.fontSize}px`,
    });
  }
}
