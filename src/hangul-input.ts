/**
 * Korean input for xterm.js inside WebKit (Tauri's web view on macOS).
 *
 * WebKit's Korean input method fires no composition events. It inserts the first letter of a
 * syllable with `insertText`, then rewrites it in place with `insertReplacementText`. xterm.js
 * forwards only `insertText`, so 안녕 would arrive as ㅇㄴ.
 * See https://github.com/xtermjs/xterm.js/issues/6284. Remove this once a release fixes it.
 *
 * The syllable being typed is held here and sent once it can no longer change.
 */
export interface HangulInputOptions {
  /** Sends finished text to the terminal. */
  send(text: string): void;
  /** Shows the syllable being typed. An empty string hides it. */
  preview(text: string): void;
  enabled(): boolean;
}

const HANGUL = /^[\u1100-\u11ff\u3130-\u318f\ua960-\ua97f\uac00-\ud7ff]+$/;
const LONE_MODIFIERS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Fn"]);
const IME_KEYCODE = 229;

export class HangulInput {
  private held = "";
  private composing = false;
  private options: HangulInputOptions;

  /** `host` must contain xterm's textarea, so that capture listeners run before xterm's own. */
  constructor(host: EventTarget, options: HangulInputOptions) {
    this.options = options;
    host.addEventListener("compositionstart", () => (this.composing = true), true);
    host.addEventListener("compositionend", () => (this.composing = false), true);
    host.addEventListener("input", (event) => this.onInput(event as InputEvent), true);
    host.addEventListener("keydown", (event) => this.onKeydown(event as KeyboardEvent), true);
    host.addEventListener("blur", () => this.flush(), true);
    host.addEventListener("mousedown", () => this.flush(), true);
    host.addEventListener("paste", () => this.flush(), true);
  }

  flush(): void {
    const text = this.held;
    this.hold("");
    if (text) this.options.send(text);
  }

  private onInput(event: InputEvent): void {
    // Chromium, and WebKit's Japanese and Chinese input, use composition events. xterm handles those.
    if (this.composing || !this.options.enabled()) return;
    const text = event.data ?? "";
    switch (event.inputType) {
      case "insertText":
        this.flush();
        if (!HANGUL.test(text)) return;
        this.hold(text);
        break;
      case "insertReplacementText":
        if (!this.held) return;
        this.hold(text);
        break;
      case "deleteContentBackward":
        if (!this.held) return;
        this.hold("");
        break;
      default:
        return;
    }
    event.stopPropagation();
  }

  private onKeydown(event: KeyboardEvent): void {
    if (event.keyCode === IME_KEYCODE || LONE_MODIFIERS.has(event.key)) return;
    // The finished syllable has to reach the terminal before the key that ended it.
    this.flush();
  }

  private hold(text: string): void {
    if (text === this.held) return;
    this.held = text;
    this.options.preview(text);
  }
}
