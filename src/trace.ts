const EVENTS = ["keydown", "input", "compositionstart", "compositionupdate", "compositionend"];
const LIMIT = 500;

/** Records raw input events, to compare a real input method with what this app assumes. */
export class InputTrace {
  enabled = false;
  private lines: string[] = [];

  /** Records what is typed inside elements that match `selector`. */
  constructor(selector: string) {
    // On the window, so that it runs before the listeners that stop events.
    for (const type of EVENTS) {
      window.addEventListener(
        type,
        (event) => {
          if ((event.target as Element).closest(selector)) this.record(event);
        },
        true,
      );
    }
  }

  sent(text: string): void {
    this.add(`  -> ${JSON.stringify(text)}`);
  }

  text(): string {
    return [navigator.userAgent, ...this.lines].join("\n");
  }

  clear(): void {
    this.lines = [];
  }

  private record(event: Event): void {
    const { key, keyCode } = event as KeyboardEvent;
    const { inputType, data } = event as InputEvent;
    this.add(`${event.type} ${JSON.stringify({ key, keyCode, inputType, data })}`);
  }

  private add(line: string): void {
    if (this.enabled) this.lines = [...this.lines, line].slice(-LIMIT);
  }
}
