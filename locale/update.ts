import { readFileSync, writeFileSync } from "node:fs";
import { CORE, coreKeys, SCREEN, screenKeys } from "./sources.ts";
import type { Catalog } from "./strings.ts";

/** `npm run locale`: sorts both catalogs, drops what no source says any more, and names what still needs English. */
for (const [file, places] of [
  [SCREEN, screenKeys()],
  [CORE, coreKeys()],
] as const) {
  const catalog = JSON.parse(readFileSync(file, "utf8")) as Catalog;
  const used = (key: string) => {
    const [text, only] = key.split(" @src/");
    return places.some((place) => place.key === text && (!only || place.file === `src/${only}`));
  };
  const kept = Object.entries(catalog).filter(([key]) => used(key));
  const missing = new Map(places.filter(({ key }) => !(key in catalog)).map((place) => [place.key, place]));
  // Left empty, so that `npm test` fails until somebody writes them.
  const all = [...kept, ...[...missing.keys()].map((key) => [key, ""] as const)];
  all.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  writeFileSync(file, `${JSON.stringify(Object.fromEntries(all), null, 2)}\n`);
  missing.forEach(({ key, file, line }) => console.log(`${file}:${line} ${key}`));
}
