import { Channel, invoke } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { asPaste, trimSelection } from "./copy.ts";
import { HangulInput } from "./hangul-input.ts";
import { onThemeChange, terminalTheme } from "./theme.ts";
import { onUiChange, terminalOptions, uiSettings } from "./ui-settings.ts";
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

/** For how long after connecting Herdr still sends the screen as it was. */
const REDRAW_MS = 2000;

interface OpenedTerminal {
  view: number;
  terminal: string;
}

export interface TerminalViewOptions {
  hangulFix(): boolean;
  onSend(text: string): void;
  /** Something new was drawn. The screen as it was when the view connected does not count. */
  onOutput(): void;
  onClosed(): void;
  onError(message: string): void;
}

/** A view of one Herdr terminal. Herdr keeps the scrollback, so xterm only draws the screen. */
export class TerminalView {
  private term = new Terminal({
    scrollback: 0,
    ...terminalOptions(uiSettings()),
    ...terminalTheme(),
  });
  private fit = new FitAddon();
  private wheel = new WheelLines();
  private previewElement = document.createElement("div");
  private resizing: ResizeObserver;
  private stopTheme = onThemeChange(() => Object.assign(this.term.options, terminalTheme()));
  private stopUi = onUiChange(() => {
    Object.assign(this.term.options, terminalOptions(uiSettings()));
    this.resize();
  });
  private hangul: HangulInput;
  /** The core's ID for this view while it is connected. */
  private view: number | undefined;
  private disposed = false;
  private connectedAt = Infinity;
  private queue: Promise<unknown> = Promise.resolve();
  private host: HTMLElement;
  private options: TerminalViewOptions;

  constructor(host: HTMLElement, options: TerminalViewOptions) {
    this.host = host;
    this.options = options;
    this.term.loadAddon(this.fit);
    this.term.open(host);
    this.resize();
    this.previewElement.className = "hangul-preview";
    this.previewElement.hidden = true;
    this.screen.append(this.previewElement);

    this.hangul = new HangulInput(host, {
      enabled: options.hangulFix,
      send: (text) => this.input(text),
      preview: (text) => this.preview(text),
    });
    this.term.onData((text) => this.input(text));
    this.term.onResize(({ cols, rows }) => this.send({ type: "terminal.resize", cols, rows }));
    this.term.attachCustomWheelEventHandler((event) => this.onWheel(event));
    host.addEventListener("paste", (event) => this.onPaste(event), true);
    host.addEventListener("copy", (event) => this.onCopy(event), true);
    // The drag can end outside the terminal.
    host.addEventListener("mousedown", () =>
      window.addEventListener("mouseup", () => this.copySelected(), { once: true }),
    );

    let pending = 0;
    this.resizing = new ResizeObserver(() => {
      cancelAnimationFrame(pending);
      pending = requestAnimationFrame(() => this.resize());
    });
    this.resizing.observe(host);
  }

  /** Shows `terminal`, or a new one if it is missing or has ended. Returns the ID of what it shows. */
  async connect(terminal: string | undefined): Promise<string> {
    const events = new Channel<string>();
    events.onmessage = (line) => this.onEvent(JSON.parse(line) as HerdrEvent);
    const { cols, rows } = this.term;
    const opened = await invoke<OpenedTerminal>("open_terminal", {
      terminal,
      cols,
      rows,
      onEvent: events,
    });
    this.view = opened.view;
    this.connectedAt = Date.now();
    if (this.disposed) {
      this.leave();
    } else if (this.term.cols !== cols || this.term.rows !== rows) {
      this.send({ type: "terminal.resize", cols: this.term.cols, rows: this.term.rows });
    }
    return opened.terminal;
  }

  focus(): void {
    this.term.focus();
  }

  async history(lines: number): Promise<string> {
    return invoke<string>("read_history", { view: this.view, lines });
  }

  /** Stops showing the terminal. What runs in it goes on. */
  dispose(): void {
    this.hangul.flush();
    this.disposed = true;
    this.resizing.disconnect();
    this.stopTheme();
    this.stopUi();
    this.leave();
    this.term.dispose();
    this.previewElement.remove();
  }

  private leave(): void {
    const { view } = this;
    if (view === undefined) return;
    this.view = undefined;
    // After the queue, so that the last keystrokes still arrive.
    this.queue = this.queue.then(() => invoke("leave_terminal", { view })).catch(() => {});
  }

  /** A pane behind another tab has no size. Its terminal keeps the last one. */
  private resize(): void {
    if (this.host.clientWidth > 0 && this.host.clientHeight > 0) this.fit.fit();
  }

  private get screen(): HTMLElement {
    return this.host.querySelector<HTMLElement>(".xterm-screen")!;
  }

  private onEvent(event: HerdrEvent): void {
    if (this.disposed) return;
    if (event.type === "terminal.closed") {
      this.leave();
      this.options.onClosed();
      return;
    }
    this.term.write(Uint8Array.from(atob(event.bytes), (char) => char.charCodeAt(0)));
    if (Date.now() - this.connectedAt > REDRAW_MS) this.options.onOutput();
  }

  private input(text: string): void {
    this.options.onSend(text);
    this.send({ type: "terminal.input", text });
  }

  /** One call at a time, so that keystrokes cannot overtake each other. */
  private send(command: TerminalCommand): void {
    const { view } = this;
    if (view === undefined) return;
    this.queue = this.queue
      .then(() => invoke("send_terminal", { view, command }))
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

  private copySelected(): void {
    if (this.disposed || !uiSettings().copyOnSelect || !this.term.hasSelection()) return;
    navigator.clipboard
      .writeText(trimSelection(this.term.getSelection()))
      .catch((error) => this.options.onError(`복사하지 못했습니다: ${error}`));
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
