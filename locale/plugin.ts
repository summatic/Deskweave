import { readFileSync } from "node:fs";
import { relative } from "node:path";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";
import { type Catalog, translated } from "./strings.ts";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const CATALOG = fileURLToPath(new URL("en.json", import.meta.url));
const CORE = fileURLToPath(new URL("../src/core.ts", import.meta.url));

/** Our own modules, without the ones that do the translating. */
const isOurs = (id: string) => /^src\/.*\.tsx?$/.test(id) && !/^src\/(core|core-text|language)\.ts$/.test(id);

export function language(): Plugin {
  const pathOf = (id: string) => relative(ROOT, id.split("?")[0]).replaceAll("\\", "/");
  return {
    name: "deskweave-language",
    enforce: "pre",
    resolveId: (source, importer) => (source === "@tauri-apps/api/core" && importer && isOurs(pathOf(importer)) ? CORE : null),
    transform(code, id) {
      const file = pathOf(id);
      if (!isOurs(file)) return null;
      this.addWatchFile(CATALOG);
      const catalog = JSON.parse(readFileSync(CATALOG, "utf8")) as Catalog;
      return { code: translated(code, file, catalog).code, map: null };
    },
  };
}
