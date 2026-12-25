import { InputTrace } from "./trace.ts";

/** For checking Korean input on a real Mac. It covers every terminal of the window. */
export const inputSettings = {
  trace: new InputTrace(".terminal"),
};
