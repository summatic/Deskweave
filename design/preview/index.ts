import { LOOKS } from "../../src/looks.ts";
import { THEMES } from "../../src/themes.ts";
import { SCREENS } from "./screens.ts";

/** Shows the app's screens in frames. The choices stay in the address, so a reload or a link brings them back. */
const PARTS = "공통 부품";
const ALL = "all";
const form = document.querySelector("form")!;
const pages = document.querySelector("#pages")!;
const alone = document.querySelector<HTMLAnchorElement>("#alone")!;
const field = (name: string) => form.elements.namedItem(name) as HTMLSelectElement;

for (const name of [PARTS, ...SCREENS.map(([name]) => name)]) field("screen").add(new Option(name));
for (const { id, name } of [{ id: "system", name: "시스템 설정" }, { id: ALL, name: "모든 테마" }, ...THEMES]) field("theme").add(new Option(name, id));
for (const { id, name } of LOOKS) field("look").add(new Option(name, id));
new URLSearchParams(location.hash.slice(1)).forEach((value, name) => (field(name).value = value));

function show(): void {
  const { screen, theme, look, space, language } = Object.fromEntries(new FormData(form)) as Record<string, string>;
  history.replaceState(null, "", `#${new URLSearchParams({ screen, theme, look, space, language })}`);
  const [, kind, params = {}] = SCREENS.find(([name]) => name === screen) ?? [PARTS];
  const address = (theme: string) => {
    const query = new URLSearchParams({ theme, look, space, language });
    if (kind) query.set("open", kind);
    if (kind) query.set("params", JSON.stringify(params));
    return `${screen === PARTS ? "parts" : "app"}.html?${query}`;
  };
  const themes = theme === ALL ? THEMES.map(({ id }) => id) : [theme];
  pages.className = theme === ALL ? ALL : "";
  pages.replaceChildren(...themes.map((theme) => Object.assign(document.createElement("iframe"), { src: address(theme), title: theme })));
  alone.href = address(themes[0]);
}
form.addEventListener("change", show);
show();
