import { createElement, Fragment, isValidElement, type ReactNode } from "react";
import { filled, inEnglish } from "./core-text.ts";

/** The core opens the window with it, and opens the page again when the user chooses another. See language.rs. */
export const english = new URLSearchParams(location.search).get("language") === "en";
document.documentElement.lang = english ? "en" : "ko";

/** The build puts these around every Korean text in the source, see locale/strings.ts. Nobody writes them by hand. */
export const say = (korean: string, translation: string, ...values: unknown[]): string =>
  filled(english ? translation : korean, values);

/** For a text with parts of the page in it. */
export function sayAll(korean: string, translation: string, ...values: ReactNode[]): ReactNode {
  const parts = (english ? translation : korean).split(/(\{\d+(?:\|[^{}]*)?\})/);
  const shown = parts.map((part) => {
    const [, at, words] = /^\{(\d+)(\|.*)?\}$/.exec(part) ?? [];
    if (at === undefined) return part;
    return words ? filled(part, values) : values[Number(at)];
  });
  return shown.some(isValidElement) || shown.some(Array.isArray) ? createElement(Fragment, null, ...shown) : joined(shown);
}

/** One text where there are only texts and numbers, as React would show them. */
const joined = (parts: ReactNode[]): string => parts.filter((part) => part !== null && typeof part !== "boolean").join("");

/** A text of the core that reaches the page some other way than as an answer. */
export const coreText = (text: string): string => (english ? inEnglish(text) : text);
