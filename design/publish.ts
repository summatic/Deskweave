/**
 * Writes the files of the design system page from the app's own code and design/system.md.
 *
 *   node design/publish.ts <folder>
 *
 * The page's index (project/design-system.json) names what was uploaded to it, so it is not made here.
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { STATE_NAMES, STATES } from "../src/states.ts";
import { stateColors, THEMES } from "../src/themes.ts";

const out = process.argv[2];
if (!out) throw new Error("Give the folder to write to.");

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
function write(path: string, text: string): void {
  const file = join(out, "project", path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
}

/** The page shows eight themes at most. */
const themes = THEMES.slice(0, 8);
const left = THEMES.slice(8).map(({ name }) => name);

const measures = read("src/design/tokens.css");
const parts = read("src/design/parts.css");

/** What each token is for. A token without a line here stops the script. */
const USAGE: Record<string, string> = {
  bg: "글과 터미널의 바탕.",
  chrome: "막대, 옆 메뉴, 떠 있는 메뉴와 대화상자의 바탕.",
  raised: "버튼, 마우스를 올린 줄, 고른 줄.",
  line: "영역을 나누는 선과 버튼, 입력칸의 테두리.",
  text: "본문. bg, chrome, raised 위에서 읽힙니다.",
  muted: "덧붙이는 설명과 대기 상태. 본문에는 쓰지 않습니다.",
  personal: "쪽빛. 개인 창의 색이라 창 안에서는 accent로 씁니다.",
  work: "치자색. 회사 창의 색이라 창 안에서는 accent로 씁니다.",
  error: "실패한 이유와 실패 상태.",
  "state-running": "실행 중.",
  "state-feedback": "사용자의 답을 기다림. 기다리는 수의 바탕이기도 합니다.",
  "state-done": "완료.",
  "added-ink": "더한 코드의 글자. added-bg 위에 씁니다.",
  "removed-ink": "지운 코드의 글자. removed-bg 위에 씁니다.",
  "added-bg": "더한 줄의 바탕.",
  "removed-bg": "지운 줄의 바탕.",
  "added-mark": "한 줄 안에서 더한 글자의 바탕.",
  "removed-mark": "한 줄 안에서 지운 글자의 바탕.",
  "font-small": "목록의 둘째 줄, 시각, 묶음 이름, 수.",
  "font-body": "화면의 기본 글, 설명, 코드. 한 줄은 20px입니다.",
  "font-title": "창과 대화상자의 제목.",
  "font-large": "문서의 큰 제목처럼 드물게 쓰는 크기.",
  "space-4": "한 덩어리 안의 좁은 틈.",
  "space-8": "아이콘과 글 사이, 나란한 버튼 사이, 입력칸 안쪽.",
  "space-12": "카드 안쪽, 버튼의 좌우.",
  "space-16": "창의 가장자리, 묶음 사이.",
  "space-24": "대화상자의 가장자리, 큰 묶음 사이.",
  "radius-small": "버튼, 입력칸, 글 속의 코드.",
  "radius-card": "카드, 메뉴, 말풍선.",
  "radius-dialog": "대화상자와 비서의 입력칸.",
  "radius-round": "기다리는 수.",
  "shadow-menu": "메뉴에만 씁니다.",
};
function usage(name: string): string {
  if (!USAGE[name]) throw new Error(`Say in design/publish.ts what ${name} is for.`);
  return USAGE[name];
}

const measured = (start: string) =>
  [...measures.matchAll(/^ {2}--([\w-]+): (.+);$/gm)]
    .filter(([, name]) => name.startsWith(start))
    .map(([, name, value]) => ({ name, value, usage: usage(name) }));

/** The page reads plain colours only, so this does what CSS's color-mix does in sRGB. */
function mixed(value: string, colors: Record<string, string>): string {
  const [, one, share, other] = value.match(/^color-mix\(in srgb, var\(--([\w-]+)\) (\d+)%, var\(--([\w-]+)\)\)$/)!;
  const channels = [1, 3, 5].map((at) => {
    const [x, y] = [one, other].map((name) => Number.parseInt(colors[name].slice(at, at + 2), 16));
    return Math.round((x * Number(share) + y * (100 - Number(share))) / 100).toString(16).padStart(2, "0");
  });
  return `#${channels.join("")}`;
}

const palettes = themes.map((theme) => {
  const [, removed, added] = theme.ansi.split(" ");
  const states = Object.entries(stateColors(theme)).map(([name, color]) => [`state-${name}`, color]);
  const colors: Record<string, string> = { ...theme.colors, ...Object.fromEntries(states) };
  const lines = [...measures.matchAll(/^ {2}--((?:added|removed)-\w+): (.+);$/gm)];
  return { ...colors, ...Object.fromEntries(lines.map(([, name, value]) => [name, mixed(value, { ...colors, added, removed })])) };
}) as Record<string, string>[];
const colors = Object.keys(palettes[0]).map((name) => ({
  name,
  value: Object.fromEntries(themes.map(({ id }, at) => [id, palettes[at][name]])),
  usage: usage(name),
}));

const families = {
  sans: measures.match(/font: .+? \/ var\(--leading\) (.+);/)![1],
  mono: measures.match(/--mono: (.+);/)![1],
};
const shadow = measured("shadow-");
const lengths = { spacing: measured("space-"), radius: measured("radius-") };
const styles = measured("font-").map(({ name, value, usage }) => ({
  name,
  fontSize: value,
  lineHeight: 1.5,
  fontWeight: name === "font-title" || name === "font-large" ? 600 : 400,
  sample: "한 책상에 엮는 작업 공간 Aa 123",
  usage,
}));

write(
  "tokens.json",
  JSON.stringify(
    {
      name: "Deskweave",
      version: 1,
      color: { themes: themes.map(({ id, name }) => ({ id, name })), tokens: colors },
      type: { fonts: [], families, groups: [{ name: "화면", family: "sans", styles }] },
      spacing: { tokens: lengths.spacing },
      radius: { tokens: lengths.radius },
      shadow: { tokens: shadow },
    },
    null,
    2,
  ),
);

const rule = (selector: string, lines: [string, string][]) => `${selector} {\n${lines.map(([name, value]) => `  ${name}: ${value};\n`).join("")}}\n`;
write(
  "tokens.css",
  [
    "/* Deskweave 디자인 시스템 — generated from tokens.json */\n",
    ...themes.map(({ id, type }, at) =>
      rule(`${at ? "" : ":root, "}[data-theme="${id}"]`, [
        ["color-scheme", type],
        ...Object.entries(palettes[at]).map(([name, color]): [string, string] => [`--${name}`, color]),
      ]),
    ),
    rule(":root", [
      ...[...lengths.spacing, ...lengths.radius, ...shadow].map(({ name, value }): [string, string] => [`--${name}`, value]),
      ["--font-sans", families.sans],
      ["--font-mono", families.mono],
    ]),
    ...styles.map(({ name, fontSize, lineHeight, fontWeight }) =>
      rule(`.${name}`, [
        ["font-family", "var(--font-sans)"],
        ["font-size", fontSize],
        ["line-height", String(lineHeight)],
        ["font-weight", String(fontWeight)],
      ]),
    ),
  ].join("\n"),
);

// The mixed colours are in tokens.css already, without the terminal colours they are made of.
const rest = measures.replace(/^ {2}--(added|removed)-.+\n/gm, "").replace(/ {2}\/\* Changed lines.+\n\n/, "");
write(
  "components/bundle.css",
  `${rest}\n${parts}\n${read("src/state.css")}
body {
  margin: 0;
  background: var(--bg);
  color: var(--text);
}

/* The page takes a preview's own background away. */
.ground {
  padding: var(--space-16);
  border-radius: var(--radius-card);
  background: var(--bg);
}

.line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-8);
}
`,
);

const icons = [...read("src/icons.tsx").matchAll(/export const (\w+)Icon = [^"]+path="([^"]+)"/g)].map(([, name, path]) => ({
  name,
  // The dots of More need the thick round line that the work list gives them.
  svg: `<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"${name === "More" ? ' style="stroke-width: 2; stroke-linecap: round"' : ""}><path d="${path}"/></svg>`,
}));
const icon = (wanted: string) => icons.find(({ name }) => name === wanted)!.svg;
const mark = (state: string, name: string) => `<span class="state-mark" data-state="${state}" role="img" aria-label="${name}"></span>`;

/** Made-up content in the app's own markup. */
const PREVIEWS: Record<string, { group: string; height: number; html: string }> = {
  Button: {
    group: "누르고 적기",
    height: 144,
    html: `<div class="line">
  <button class="primary">승인하고 원본에 적용</button>
  <button>수정 지시</button>
  <button class="quiet">새 주제</button>
  <button class="quiet" aria-label="닫기">${icon("Close")}</button>
</div>
<div class="line" style="margin-top: var(--space-12)">
  <button class="primary" disabled>답 보내기</button>
  <button disabled>저장됨</button>
</div>
<div class="line" data-window="work" style="margin-top: var(--space-12)">
  <button class="primary">회사 창의 다음 할 일</button>
</div>`,
  },
  Field: {
    group: "누르고 적기",
    height: 150,
    html: `<div class="line">
  <input aria-label="작업 찾기" placeholder="작업 찾기">
  <select aria-label="상태"><option>모든 상태</option></select>
  <label class="line"><input type="checkbox" checked>커서 깜박이기</label>
</div>
<textarea aria-label="답" rows="2" placeholder="직접 답하거나 고칠 점을 적어 주세요" style="box-sizing: border-box; width: 100%; max-width: 420px; margin-top: var(--space-12)"></textarea>`,
  },
  State: {
    group: "알리기",
    height: 60,
    html: `<div class="line" style="gap: var(--space-24)">
${STATES.map((state) => `  <span class="line">${mark(state, STATE_NAMES[state])}<span class="state" data-state="${state}">${STATE_NAMES[state]}</span></span>`).join("\n")}
</div>`,
  },
  Count: {
    group: "알리기",
    height: 64,
    html: `<div class="line" style="gap: var(--space-24)">
  <button>오른쪽 패널 <span class="count">3</span></button>
  <button>작업면 <span class="unread" role="img" aria-label="새 출력"></span></button>
</div>`,
  },
  Message: {
    group: "알리기",
    height: 130,
    html: `<p class="muted" style="margin: 0">Mac에 설치된 고정폭 글꼴의 이름을 적습니다.</p>
<p class="error" style="margin: var(--space-8) 0 0">확인 명령이 실패했습니다: npm test</p>
<div class="empty">아직 작업이 없습니다. +를 눌러 시작하세요.</div>`,
  },
  Row: {
    group: "담기",
    height: 150,
    html: `<div style="width: 232px">
  <button class="quiet row" aria-current="true">검색 속도 개선</button>
  <button class="quiet row">이번 주 회의록 정리</button>
  <button class="quiet row">장보기.md</button>
</div>`,
  },
  Bar: {
    group: "담기",
    height: 90,
    html: `<div class="bar">
  <h2 class="bar-title">검색 속도 개선</h2>
  <div class="segments"><button aria-pressed="true">편집</button><button aria-pressed="false">실행</button></div>
  <button class="primary">저장</button>
</div>`,
  },
  Segments: {
    group: "담기",
    height: 80,
    html: `<div class="segments"><button aria-pressed="true">리뷰할 PR<small>3</small></button><button aria-pressed="false">내 PR<small>1</small></button></div>`,
  },
  Lines: {
    group: "담기",
    height: 150,
    html: `<ul class="lines" style="margin: 0">
  <li><span class="line-text"><strong>아침 정리</strong><small>평일 09:00</small></span><button>수정</button><button class="quiet muted">삭제</button></li>
  <li><span class="line-text"><strong>주간 보고</strong><small>금요일 17:00</small></span><button>수정</button><button class="quiet muted">삭제</button></li>
</ul>`,
  },
  Tree: {
    group: "담기",
    height: 150,
    html: `<div style="width: 232px">
  <details class="fold" open><summary>요리 <small>2</small></summary>
    <div style="padding-left: var(--space-16)"><button class="quiet row">김치찌개</button><button class="quiet row" aria-current="true">된장찌개</button></div>
  </details>
  <details class="fold"><summary>집 <small>1</small></summary></details>
</div>`,
  },
  Tag: {
    group: "알리기",
    height: 70,
    html: `<span>레시피 인쇄 화면 <span class="tag">초안</span> <span class="tag">bug</span></span>`,
  },
  Card: {
    group: "담기",
    height: 210,
    html: `<div class="line" style="align-items: flex-start; gap: var(--space-12)">
  <div class="card" data-state="feedback" style="width: 260px">
    <strong>검색 속도 개선</strong>
    <span>색인을 만드는 시점을 정해 주세요.</span>
    <div class="line"><button class="primary">승인하고 원본에 적용</button></div>
  </div>
  <div class="card" style="width: 260px">
    <strong>이번 주 회의록 정리</strong>
    <span class="muted">회의록 세 개를 읽고 있습니다.</span>
  </div>
</div>
<div class="note" style="margin-top: var(--space-12); max-width: 420px">Evoroute가 응답하지 않습니다. <button>다시 연결</button></div>`,
  },
  Fold: {
    group: "담기",
    height: 130,
    html: `<details class="fold"><summary>스킬 <small>없음</small></summary></details>
<details class="fold" open><summary>가드레일</summary><p class="muted">지시문과 달리 봇이 어길 수 없습니다.</p></details>`,
  },
  Progress: {
    group: "담기",
    height: 80,
    html: `<div class="progress" aria-hidden="true"><span data-state="done"></span><span data-state="running"></span><span data-state="waiting"></span></div>
<p style="margin: var(--space-8) 0 0">노드 3개 중 1개 완료 · 지금: 색인 만들기</p>`,
  },
  Call: {
    group: "담기",
    height: 130,
    html: `<details class="fold"><summary style="font-weight: 400">읽기 <code>src/search.ts</code> <small>0.1초</small></summary></details>
<details class="fold" open><summary style="font-weight: 400">명령 <code>npm test</code> <small>실패 · 4초</small></summary><pre class="code">1 failed</pre></details>`,
  },
  Avatar: {
    group: "담기",
    height: 64,
    html: `<div class="line">
  <span class="avatar" aria-hidden="true">다</span>
  <strong>다라</strong>
  <span class="muted font-small">오후 2:10</span>
</div>`,
  },
  Bubble: {
    group: "담기",
    height: 160,
    html: `<div style="display: grid; gap: var(--space-4); max-width: 420px">
  <div class="day">12월 25일 금요일</div>
  <div class="bubble">토요일 아침 8시에 입구에서 만나요.</div>
  <div class="bubble" data-mine style="justify-self: end">네, 8시에 갈게요</div>
</div>`,
  },
  Prose: {
    group: "담기",
    height: 230,
    html: `<div class="prose" style="max-width: 420px">
  <p>색인을 <strong>저장할 때</strong> 만들면 검색이 빨라집니다.</p>
  <ul><li>처음 한 번은 <code>npm run index</code>를 실행합니다.</li><li>그다음은 저절로 바뀝니다.</li></ul>
  <blockquote><p>검색이 너무 느려요.</p></blockquote>
  <table><thead><tr><th>방법</th><th>걸린 시간</th></tr></thead><tbody><tr><td>지금</td><td>4초</td></tr><tr><td>색인</td><td>0.1초</td></tr></tbody></table>
</div>`,
  },
  Code: {
    group: "담기",
    height: 110,
    html: `<div>볼 채널에서 <code>/invite @Deskweave</code>를 입력합니다.</div>
<pre class="code" style="max-width: 420px">$ npm test
155 passed</pre>`,
  },
  Menu: {
    group: "띄우기",
    height: 180,
    html: `<div class="menu" style="position: static; width: 220px; max-height: none; margin: 0">
  <span class="menu-title">이 작업</span>
  <button>이름 바꾸기</button>
  <button>결과 보기</button>
  <button>삭제</button>
</div>`,
  },
  Dialog: {
    group: "띄우기",
    height: 190,
    html: `<dialog open style="position: static; margin: 0; width: 360px; padding: var(--space-24)">
  <strong class="font-title">작업을 목록에서 지울까요?</strong>
  <p style="margin: var(--space-8) 0 var(--space-16)">목록에서만 사라지고 기록은 지난 기록에 남습니다.</p>
  <div class="line" style="justify-content: flex-end">
    <button autofocus>취소</button>
    <button>목록에서 지우기</button>
  </div>
</dialog>`,
  },
  Icon: {
    group: "그림",
    height: 130,
    html: `<div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(84px, 1fr)); gap: var(--space-16)">
${icons.map(({ name, svg }) => `  <span class="muted font-small" style="display: grid; justify-items: center; gap: var(--space-8)"><span style="color: var(--text)">${svg}</span>${name}</span>`).join("\n")}
</div>`,
  },
};

/** The page has no windows, so a preview says itself when it shows the work window. */
const page = (marker: string, body: string) =>
  `<!-- @dsCard ${marker} -->\n<!DOCTYPE html>\n<html lang="ko">\n<meta charset="utf-8">\n<style>[data-window="work"] { --accent: var(--work); }</style>\n<body>\n<div class="ground">\n${body}\n</div>\n</body>\n</html>\n`;

const [title, ...sections] = read("design/system.md").split(/^## /m);
const guides = sections.find((section) => section.startsWith("부품"))!;
const intro = title.replace(/^# .+\n/, "").trim();
const book = sections.filter((section) => section !== guides).map((section) => `## ${section.trim()}`);
const repo = "https://github.com/summatic/deskweave/blob/develop";
write(
  "README.md",
  `${[intro, ...book].join("\n\n").replaceAll("](interaction-spec.md)", `](${repo}/design/interaction-spec.md)`)}

## 이 페이지

- 앱의 코드에서 만든 페이지입니다. 고칠 때는 [코드](${repo}/docs/development.md)를 고치고 다시 만듭니다. 값이 다르면 코드가 맞습니다.
- 페이지에는 테마를 여덟 개까지 넣을 수 있어 ${left.join("와 ")}는 뺐습니다. 앱에는 있습니다.
- \`accent\`는 창에 따라 \`personal\`이나 \`work\`가 되는 이름이라 색 목록에는 없고 \`components/bundle.css\`에 있습니다.
`,
);

const guide = Object.fromEntries(guides.split(/^### /m).slice(1).map((part) => [part.split("\n")[0].trim(), part.split("\n").slice(1).join("\n").trim()]));
const missing = [...Object.keys(guide), ...Object.keys(PREVIEWS)].filter((name) => !guide[name] || !PREVIEWS[name]);
if (missing.length) throw new Error(`Both design/system.md and design/publish.ts need: ${missing.join(", ")}`);
for (const [name, { group, height, html }] of Object.entries(PREVIEWS)) {
  write(`components/${name}/README.md`, `${guide[name]}\n`);
  write(`components/${name}/preview.html`, page(`group="${group}" height=${height}`, html));
}
write("components/Cover/preview.html", read("design/cover.html"));
