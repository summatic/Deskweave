import { readdirSync, readFileSync } from "node:fs";
import { type Found, coreStrings, translated } from "./strings.ts";

const at = (path: string) => new URL(`../${path}`, import.meta.url);
export const SCREEN = at("locale/en.json");
export const CORE = at("locale/core.en.json");

export interface Place extends Found {
  file: string;
}

const read = (folder: string, wanted: RegExp, find: (code: string, file: string) => Found[]): Place[] =>
  readdirSync(at(folder), { recursive: true, encoding: "utf8" })
    .filter((name) => wanted.test(name))
    .sort()
    .map((name) => `${folder}/${name}`)
    .flatMap((file) => find(readFileSync(at(file), "utf8"), file).map((found) => ({ ...found, file })));

export const screenKeys = () => read("src", /\.tsx?$/, (code, file) => translated(code, file, {}).found);
export const coreKeys = () => read("src-tauri/src", /\.rs$/, coreStrings);
