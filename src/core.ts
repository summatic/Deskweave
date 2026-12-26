import { invoke as ask, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { answerInEnglish, inEnglish } from "./core-text.ts";
import { english } from "./language.ts";

/** Takes the place of Tauri's own module for the whole page, see locale/plugin.ts. */
export * from "@tauri-apps/api/core";

export async function invoke<Answer>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<Answer> {
  if (!english) return ask<Answer>(command, args, options);
  try {
    return answerInEnglish(await ask<Answer>(command, args, options)) as Answer;
  } catch (reason) {
    throw typeof reason === "string" ? inEnglish(reason) : reason;
  }
}
