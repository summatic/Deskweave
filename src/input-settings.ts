import { InputTrace } from "./trace.ts";

/** Switches for checking Korean input on a real Mac. They cover every terminal of the window. */
export const inputSettings = {
  hangulFix: true,
  trace: new InputTrace(".terminal"),
};
