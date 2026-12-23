/** Turns wheel events, which arrive in pixels on a trackpad, into whole terminal lines. */
export class WheelLines {
  private rest = 0;

  add(delta: number, mode: number, lineHeight: number, pageLines: number): number {
    const lines = mode === 1 ? delta : mode === 2 ? delta * pageLines : delta / lineHeight;
    if (Math.sign(lines) !== Math.sign(this.rest)) this.rest = 0;
    this.rest += lines;
    const whole = Math.trunc(this.rest) || 0; // avoids -0
    this.rest -= whole;
    return whole;
  }
}
