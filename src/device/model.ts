/** What src-tauri/src/device answers, and how the user's input becomes input of the device. No DOM here, for the tests. */

export type DeviceState = "missing" | "off" | "starting" | "on" | "stopping" | "elsewhere";

export interface DeviceView {
  state: DeviceState;
  /** Why the last start or stop failed. */
  problem: string | null;
  /** In the device's pixels. */
  size: [number, number];
  /** The app is pressing something in KakaoTalk, so the user has to wait. */
  busy: boolean;
}

/** Larger pictures cost more than they show. */
const LONGEST = 1600;

/** How large to draw a screen of `size` inside a box, in the page's pixels. */
export function fit([width, height]: [number, number], boxWidth: number, boxHeight: number): [number, number] {
  if (width === 0 || height === 0) return [0, 0];
  const scale = Math.min(boxWidth / width, boxHeight / height);
  return [Math.floor(width * scale), Math.floor(height * scale)];
}

/** How large a picture to ask for. Never larger than the device's own screen. */
export function pictureSize(size: [number, number], shown: [number, number], density: number): [number, number] {
  const scale = Math.min(1, (shown[0] * density) / size[0], LONGEST / Math.max(...size));
  return [Math.max(1, Math.round(size[0] * scale)), Math.max(1, Math.round(size[1] * scale))];
}

export interface Picture {
  number: number;
  width: number;
  height: number;
  pixels: Uint8ClampedArray<ArrayBuffer>;
}

/** Null if the screen did not change for a while. */
export function readPicture(bytes: ArrayBuffer): Picture | null {
  if (bytes.byteLength < 12) return null;
  const head = new DataView(bytes);
  return {
    number: head.getUint32(0, true),
    width: head.getUint32(4, true),
    height: head.getUint32(8, true),
    pixels: new Uint8ClampedArray(bytes, 12),
  };
}

const KEYS: Record<string, string> = {
  Enter: "Enter",
  Backspace: "Backspace",
  Delete: "Delete",
  ArrowUp: "ArrowUp",
  ArrowDown: "ArrowDown",
  ArrowLeft: "ArrowLeft",
  ArrowRight: "ArrowRight",
  Escape: "GoBack",
};

/** The device's key for one of the Mac's keyboard. */
export const deviceKey = (key: string): string | undefined => (Object.hasOwn(KEYS, key) ? KEYS[key] : undefined);

export type Input =
  /** `x` and `y` go from 0 to 1 over the screen. */
  | { kind: "touch"; x: number; y: number; down: boolean; moved?: boolean }
  | { kind: "key"; key: string }
  | { kind: "text"; text: string };

/**
 * Sends input one after the other, so that nothing overtakes. What waits is joined where that changes
 * nothing: a finger's moves to the last one, and texts to one.
 */
export class InputQueue {
  private waiting: Input[] = [];
  private sending = false;
  private send: (input: Input) => Promise<void>;

  constructor(send: (input: Input) => Promise<void>) {
    this.send = send;
  }

  push(input: Input): void {
    const last = this.waiting.at(-1);
    if (input.kind === "touch" && input.moved && last?.kind === "touch" && last.moved) {
      this.waiting[this.waiting.length - 1] = input;
    } else if (input.kind === "text" && last?.kind === "text") {
      this.waiting[this.waiting.length - 1] = { kind: "text", text: last.text + input.text };
    } else {
      this.waiting.push(input);
    }
    void this.run();
  }

  private async run(): Promise<void> {
    if (this.sending) return;
    this.sending = true;
    for (let input = this.waiting.shift(); input; input = this.waiting.shift()) await this.send(input);
    this.sending = false;
  }
}

/** Turns scrolling at a point into a finger that moves from there. */
export class WheelFinger {
  private at: { x: number; y: number } | null = null;
  private push: (input: Input) => void;

  constructor(push: (input: Input) => void) {
    this.push = push;
  }

  /** `dx` and `dy` are parts of the screen. */
  scroll(x: number, y: number, dx: number, dy: number): void {
    if (!this.at) {
      this.at = { x, y };
      this.push({ kind: "touch", x, y, down: true });
    }
    this.at = { x: this.at.x - dx, y: this.at.y - dy };
    this.push({ kind: "touch", ...this.at, down: true, moved: true });
    // Near an edge the device sees its own gestures. The next event starts again at the pointer.
    const inside = (part: number) => part > 0.05 && part < 0.95;
    if (!inside(this.at.x) || !inside(this.at.y)) this.end();
  }

  end(): void {
    if (this.at) this.push({ kind: "touch", ...this.at, down: false });
    this.at = null;
  }
}
