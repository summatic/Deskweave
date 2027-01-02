/** Made-up answers of the core for the preview. The app's own types keep them in step with it. */

import type { Channel } from "@tauri-apps/api/core";
import type { AccountStatus } from "../../src/accounts.ts";
import type { Bot, BotRecord, Skill } from "../../src/bots/model.ts";
import { type Evaluation, type Golden, type Mark, newExample, type Summary, type Trial, verdictOf } from "../../src/golden/model.ts";
import type { FileChange } from "../../src/changes/ChangedFiles.tsx";
import type { DeviceView } from "../../src/device/model.ts";
import type { DriveFile, DriveStatus } from "../../src/drive/model.ts";
import type { Snapshot } from "../../src/inbox/items.ts";
import type { KakaoView } from "../../src/kakao/model.ts";
import type { BrowserView } from "../../src/browser/model.ts";
import type { MachineView } from "../../src/machine/model.ts";
import type { SpaceInfo } from "../../src/pane.ts";
import type { EngineStatus, Mission, MissionDetail, MissionSummary } from "../../src/panes/agents-model.ts";
import type { Entry, Found, Past } from "../../src/panes/records-model.ts";
import type { ScheduleRow, WorkflowRow } from "../../src/panes/schedules-model.ts";
import type { Place, PullState } from "../../src/publish/model.ts";
import type { Version } from "../../src/results/model.ts";
import type { Assistants, Chat, Memory, Task, Turn } from "../../src/secretary/model.ts";
import type { Source } from "../../src/documents/markdown.ts";
import type { Brain, Change } from "../../src/settings/Brain.tsx";
import type { Network, Reached } from "../../src/settings/Network.tsx";
import type { Preferences } from "../../src/settings/preferences.ts";
import type { Feed } from "../../src/slack/feed.ts";
import type { Settings as Slack } from "../../src/slack/model.ts";
import type { FlowNode, Levels, Question, RunDetail, RunStep, Workflow } from "../../src/workflows/model.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const now = Date.now();

const spaces: Record<string, SpaceInfo> = {
  personal: { id: "personal", title: "개인", root: "/Users/me/Deskweave/personal" },
  work: { id: "work", title: "회사", root: "/Users/me/Deskweave/work" },
};
const PROJECT = "/Users/me/Deskweave/personal/projects/recipes";

const claude = { agent: "claude", model: "opus", effort: "" } as const;
const codex = { agent: "codex", model: "", effort: "" } as const;

const accounts: AccountStatus = {
  claude: {
    installed: true,
    auth: { loggedIn: true, email: "me@example.com", subscriptionType: "max" },
    usage: {
      rate_limits: {
        five_hour: { utilization: 42, resets_at: new Date(now + 2 * HOUR).toISOString() },
        seven_day: { utilization: 86, resets_at: new Date(now + 50 * HOUR).toISOString() },
      },
    },
    error: null,
  },
  codex: {
    installed: true,
    account: { account: { type: "chatgpt", email: "me@example.com", planType: "plus" } },
    limits: { rateLimits: { primary: { usedPercent: 12, windowDurationMins: 300, resetsAt: (now + HOUR) / 1000 } } },
    error: null,
  },
  warnings: [],
};

const task = (id: string, title: string, minutes: number, more: Partial<Task>): Task => ({
  id,
  title,
  instruction: title,
  folder: PROJECT,
  state: "running",
  stage: "running",
  error: null,
  workflow: "w1",
  workflows: ["w1"],
  run: "r1",
  why: "조사와 작성을 나누면 확인하기 쉽습니다.",
  saved: null,
  moved: [],
  result: null,
  versions: 0,
  handovers: [],
  hold: null,
  published: null,
  created: now - minutes * MINUTE,
  updated: now - minutes * MINUTE,
  ...more,
});

const tasks: Task[] = [
  task("t000001", "요리 앱의 검색 속도 높이기", 14, {
    state: "feedback",
    stage: null,
    versions: 2,
    result: {
      version: 2,
      notes: 2,
      status: "needs_feedback",
      conclusion: "검색이 1.8초에서 0.2초로 줄었습니다. 색인을 만드는 시점을 정해 주세요.",
      artifact: { title: "검색 속도 개선", path: "검색 속도 개선 t000001 v2.md" },
      verification: [{ what: "단위 테스트", criterion: "모두 통과", result: "42개 통과" }],
      feedback: {
        question: "색인을 언제 새로 만들까요?",
        options: [
          { label: "저장할 때마다", consequence: "늘 최신이지만 저장이 조금 느려집니다." },
          { label: "하루에 한 번", consequence: "저장은 빠르지만 새 글이 늦게 나옵니다." },
        ],
        blocks: "배포",
      },
      next: "배포 준비",
      limits: ["글이 10만 개를 넘을 때의 속도"],
      changes: true,
      applied: null,
      committed: false,
      pushed: false,
    },
  }),
  task("t000004", "즐겨찾기에서 글이 두 번 보이는 문제 고치기", 30, {
    state: "done",
    stage: null,
    versions: 1,
    result: {
      version: 1,
      notes: 0,
      status: "done",
      conclusion: "같은 글을 한 번만 보이게 했습니다.",
      artifact: { title: "즐겨찾기 수정", path: "즐겨찾기 수정 t000004 v1.md" },
      verification: [{ what: "단위 테스트", criterion: "모두 통과", result: "44개 통과" }],
      feedback: null,
      next: "없음",
      limits: [],
      changes: true,
      applied: now - 25 * MINUTE,
      committed: true,
      pushed: true,
    },
    published: {
      branch: "deskweave/t000004",
      commit: "0".repeat(40),
      at: now - 24 * MINUTE,
      pushed: true,
      pull: { repo: "example/recipes", number: 21, url: "https://github.com/example/recipes/pull/21", ended: null },
    },
  }),
  task("t000002", "이번 주 회의록 정리", 6, {
    handovers: [{ from: claude, to: codex, reason: "남은 사용량이 15% 아래입니다", at: now - 3 * MINUTE }],
  }),
  task("t000003", "사진 백업 스크립트 고치기", 95, { state: "failed", stage: null, error: "확인 명령이 실패했습니다: npm test" }),
];

const turn = (id: string, from: Turn["from"], text: string, minutes: number, more: Partial<Turn> = {}): Turn => ({
  id,
  from,
  text,
  at: now - minutes * MINUTE,
  state: "done",
  error: null,
  task: null,
  side: null,
  adopted: null,
  by: from === "secretary" ? claude : null,
  ...more,
});

const ANSWER = `**"사진 폴더"**가 테스트 기계에 없어서 실패했습니다. 오류는 이렇습니다.

> ENOENT: no such file or directory, open 'photos/1.jpg'

| 방법 | 걸리는 시간 |
|---|---|
| 시험용 사진을 넣기 | 5분 |
| 폴더가 없으면 건너뛰기 | 1분 |

1. 시험용 사진을 넣는 쪽을 권합니다.
2. 고친 뒤에는 \`npm test\`로 확인합니다.

\`\`\`sh
mkdir -p photos && npm test
\`\`\`

자세한 것은 [바꿀 내용](https://github.com/example/recipes/pull/3)과 https://github.com/example/recipes/issues/12에 있습니다. 도우미에게 보낼 글도 썼습니다.`;

const chat: Chat = {
  secretary: { ready: true, model: "opus", problem: null, hold: null },
  turns: [
    turn("u0", "user", "즐겨찾기에서 같은 글이 두 번 보여.", 31),
    turn("s0", "secretary", "원인을 찾아 고치도록 맡겼습니다.", 30, { task: "t000004" }),
    turn("u1", "user", "요리 앱 검색이 너무 느려. 원인을 찾아서 고쳐 줘.", 16),
    turn("s1", "secretary", "리드에게 맡겼습니다. 먼저 원인을 재고, 고친 뒤 테스트까지 돌립니다.", 15, { task: "t000001" }),
    turn("u2", "user", "이번 주 회의록도 한 장으로 정리해 줘.", 7, { files: [{ name: "월요일 회의록.pdf", path: "/Users/me/Deskweave/attachments/personal/f1/월요일_회의록.pdf" }] }),
    turn("s2", "secretary", "회의록 세 개를 읽고 결정과 할 일로 나누겠습니다.", 6, { task: "t000002" }),
    turn("u3", "user", "사진 백업은 왜 안 됐어?", 2),
    turn("s3", "secretary", "확인 명령이 실패했습니다. 테스트를 고친 뒤 다시 할까요?", 1, { task: "t000003" }),
    turn("u4", "user", "> 확인 명령이 실패했습니다.\n이건 왜 그런 거야? https://github.com/example/recipes/pull/3을 봐 줘. 끝나면 도우미에게 내일 날씨도 물어봐.", 1),
    turn("s4", "secretary", ANSWER, 1),
  ],
  tasks,
  sends: [
    {
      id: "m1",
      author: "secretary",
      turn: "s4",
      replaces: null,
      channel: "C1",
      channel_name: "agents",
      agent: "B1",
      agent_name: "도우미",
      text: "내일 날씨를 확인해서 알려 주세요.",
      at: now - 4 * MINUTE,
      state: "feedback",
      automatic: false,
      reason: null,
      link: null,
    },
    {
      id: "m2",
      author: "secretary",
      turn: null,
      replaces: null,
      channel: "kakaotalk",
      channel_name: "카카오톡",
      agent: "주말 등산",
      agent_name: "주말 등산",
      text: "네, 8시에 갈게요",
      at: now - 12 * MINUTE,
      state: "sent",
      automatic: false,
      reason: null,
      link: null,
    },
  ],
  answers: [],
  sides: [{ id: "side1", title: "여행 짐 목록", at: now - HOUR, closed: false }],
  topics: [],
};

const node = (id: string, name: string, x: number, y: number, after: string[], more: Partial<FlowNode> = {}): FlowNode => ({
  id,
  name,
  prompt: `${name}. 끝나면 한 문단으로 알려 주세요.`,
  mode: "ask",
  worker: { by: "level", level: "med" },
  after,
  check: "",
  x,
  y,
  ...more,
});

const workflow: Workflow = {
  id: "w1",
  name: "검색 속도 개선",
  nodes: [
    node("n1", "원인 조사", 110, 0, []),
    node("n2", "색인 만들기", 0, 110, ["n1"], { mode: "change", check: "npm test", worker: { by: "choice", ...claude } }),
    node("n3", "화면 고치기", 220, 110, ["n1"], { mode: "change" }),
    node("n4", "검토", 110, 220, ["n2", "n3"], { review: true, worker: { by: "level", level: "high" } }),
  ],
};
const levels: Levels = { high: claude, med: { agent: "claude", model: "sonnet", effort: "" }, easy: null };

const mission = (id: string, title: string, status: string, minutes: number): Mission => ({
  id,
  title,
  workflow_id: "deskweave-ask",
  status,
  end_reason: null,
  created_at: now - minutes * MINUTE,
  started_at: now - minutes * MINUTE,
  finished_at: status === "succeeded" ? now - (minutes - 5) * MINUTE : null,
  cancel_requested_at: null,
});
const missions: MissionSummary[] = [
  { ...mission("r1", "검색 속도 개선", "waiting_review", 14), workflow_id: "deskweave-flow-w1", agents: ["claude"] },
  { ...mission("m2", "README에서 오래된 설명 찾기", "running", 3), agents: ["codex"] },
  { ...mission("m3", "의존성 목록 정리", "succeeded", 80), agents: ["claude"] },
];

const step = (id: string, status: string, summary: string | null, from = 12, to = 6): RunStep => ({
  step_id: id,
  status,
  output_summary: summary,
  workspace: null,
  started_at: now - from * MINUTE,
  finished_at: status === "succeeded" ? now - to * MINUTE : null,
  attempts:
    status === "pending"
      ? []
      : [
          {
            id: `a-${id}`,
            agent: "claude",
            model: "opus",
            model_resolved: null,
            status,
            fail_class: null,
            started_at: now - from * MINUTE,
            finished_at: status === "succeeded" ? now - to * MINUTE : null,
            effort: null,
            verifications: [],
          },
        ],
});
const run: RunDetail = {
  mission: {
    ...mission("r1", "검색 속도 개선", "running", 14),
    inputs: { folder: PROJECT, prompt: "검색을 1초 안으로" },
    workspace: null,
    workspace_run: null,
    resumable: false,
  },
  steps: [
    step("n1", "succeeded", "색인 없이 모든 글을 읽고 있었습니다.", 14, 9),
    step("n2", "running", null, 9),
    step("n3", "succeeded", "입력을 멈춘 뒤에 찾도록 바꿨습니다.", 9, 6),
    step("n4", "pending", null),
  ],
  graph: workflow,
  workflow: "w1",
  first: "r1",
};
const used = (id: string, name: string, input: object, seconds: number, result?: { content: string; is_error?: boolean }) => {
  const at = (more: number) => new Date(now - 10 * MINUTE + (seconds + more) * 1000).toISOString();
  return [
    { type: "assistant", timestamp: at(0), message: { content: [{ type: "tool_use", id, name, input }] } },
    ...(result ? [{ type: "user", timestamp: at(8), message: { content: [{ type: "tool_result", tool_use_id: id, ...result }] } }] : []),
  ];
};
const LOG = [
  { type: "assistant", message: { content: [{ type: "text", text: "먼저 검색이 글을 어떻게 읽는지 보겠습니다." }] } },
  ...used("t1", "Grep", { pattern: "readAll", path: "src" }, 0, { content: "src/search.ts:11\nsrc/store.ts:4" }),
  ...used("t2", "Read", { file_path: "src/search.ts" }, 10, { content: "export function search(query: string) {\n  const all = readAll();" }),
  ...used("t3", "Bash", { command: "npm test", description: "테스트 실행" }, 22, { content: "✖ 빈 검색어는 찾지 않습니다\n1 failed", is_error: true }),
  { type: "assistant", message: { content: [{ type: "text", text: "빈 검색어를 따로 다뤄야 합니다. 고치고 다시 돌립니다." }] } },
  ...used("t4", "Edit", { file_path: "src/search.ts", old_string: "readAll()", new_string: "openIndex()" }, 40, { content: "수정했습니다." }),
  ...used("g1", "Agent", { description: "검색을 쓰는 화면 조사", subagent_type: "Explore", prompt: "검색 함수를 부르는 화면을 모두 찾아 주세요." }, 48, { content: "화면 두 곳에서 부릅니다: 목록, 즐겨찾기" }),
  ...used("g1a", "Grep", { pattern: "search\\(" }, 49, { content: "src/list.tsx:8\nsrc/favorites.tsx:21" }).map((event) => ({ ...event, parent_tool_use_id: "g1" })),
  ...used("g1b", "Read", { file_path: "src/favorites.tsx" }, 50, { content: "const found = search(words);" }).map((event) => ({ ...event, parent_tool_use_id: "g1" })),
  ...used("g2", "Agent", { description: "색인 크기 재기", subagent_type: "general-purpose", prompt: "글 1만 개로 색인의 크기를 재 주세요." }, 52),
  ...used("g2a", "Bash", { command: "node scripts/measure.js 10000" }, 53).map((event) => ({ ...event, parent_tool_use_id: "g2" })),
  ...used("t5", "Bash", { command: "npm test -- --test-name-pattern='검색'" }, 55),
]
  .map((event) => JSON.stringify(event))
  .join("\n");
const missionDetail: MissionDetail = {
  mission: { ...mission("m3", "의존성 목록 정리", "succeeded", 80), inputs: { prompt: "쓰지 않는 의존성을 찾아 주세요.", folder: PROJECT } },
  steps: [{ step_id: "main", workspace: null, attempts: step("main", "succeeded", null).attempts }],
};

const files: FileChange[] = [
  { path: "src/search.ts", old_path: null, status: "M", lines: { added: 4, removed: 2 } },
  { path: "src/index-store.ts", old_path: null, status: "A", lines: { added: 38, removed: 0 } },
];
const PATCH = `@@ -10,6 +10,8 @@ export function search
 export function search(query: string) {
-  const all = readAll();
-  return all.filter((post) => post.text.includes(query));
+  const index = openIndex();
+  const found = index.find(query);
+  // 색인이 없으면 처음 한 번만 만듭니다.
+  return found ?? rebuild().find(query);
 }
`;

const RESULT = `# 검색 속도 개선

검색이 **1.8초에서 0.2초**로 줄었습니다.

## 바꾼 것

- 글을 저장할 때 색인을 함께 고칩니다.
- 입력을 멈춘 뒤에 찾습니다.

| 글 수 | 전 | 뒤 |
|---|---|---|
| 1천 | 0.3초 | 0.1초 |
| 1만 | 1.8초 | 0.2초 |

> 색인을 언제 새로 만들지는 아직 정하지 않았습니다.
`;
const version = (number: number, more: Partial<Version>): Version => ({
  number,
  title: "검색 속도 개선",
  text: RESULT,
  path: `검색 속도 개선 t000001 v${number}.md`,
  status: "needs_feedback",
  conclusion: "검색이 빨라졌습니다.",
  notes: [],
  remark: null,
  addressed: [],
  open: false,
  ...more,
});
const versions: Version[] = [
  version(1, {
    text: RESULT.replace("0.2초**", "0.9초**"),
    notes: [{ id: "c1", start: 2, end: 3, passage: "1.8초에서 0.9초", text: "더 줄일 수 있을까요?", at: now - 40 * MINUTE }],
    remark: { action: "revise", comment: "0.5초 안으로 줄여 주세요.", at: now - 38 * MINUTE },
  }),
  version(2, {
    notes: [
      { id: "c2", start: 6, end: 7, passage: "글을 저장할 때 색인을 함께 고칩니다.", text: "저장이 느려지지 않나요?", at: now - 5 * MINUTE },
      { id: "c3", start: 0, end: 0, passage: "+  const found = index.find(query);", code: { path: "src/search.ts", side: "new", from: 12, to: 12 }, text: "빈 검색어면 바로 돌아가게 해 주세요.", at: now - 3 * MINUTE },
    ],
    addressed: [{ number: 1, done: true, how: "0.2초로 줄였습니다." }],
    open: true,
  }),
];

const entry = (id: string, title: string, state: Entry["state"], hours: number): Entry => ({
  id,
  work: `task:${id}`,
  title,
  pass: null,
  state,
  detail: "비서가 맡긴 일",
  begun: now - hours * HOUR,
  ended: now - hours * HOUR + 12 * MINUTE,
});
const entries = [entry("p1", "여름 여행 경로 비교", "done", 30), entry("p2", "사진 백업 스크립트 고치기", "failed", 52)];
const found: Found = { entries, more: false, works: entries.map(({ work, title }) => ({ id: work, name: title })), nodes: [] };
const past: Past = {
  entry: entries[0],
  order: { instruction: "기차와 버스를 비교해 줘.", brief: "시간과 값을 표로 비교", constraints: ["10만원 안"], exclusions: [], folder: null },
  run: null,
  report: {
    conclusion: "기차가 40분 빠르고 8천원 비쌉니다.",
    artifact: { title: "여름 여행 경로", body: "## 비교\n\n기차가 빠릅니다." },
    verification: [{ what: "요금", criterion: "공식 요금표", result: "맞음" }],
    feedback: null,
    next: "표 예매",
    limits: [],
  },
  artifact: null,
  remark: { action: "approve", comment: "좋아요", at: now - 29 * HOUR },
  applied: null,
};

const slack: Slack = {
  enabled: true,
  team: "우리 집",
  channels: [{ id: "C1", name: "agents" }],
  agents: [{ id: "B1", name: "도우미", channel: "C1", automatic: false, good_at: "날씨와 일정" }],
  sender: "me",
  status: {
    connection: "connected",
    problem: null,
    channels: { C1: { problem: null, last: { B1: String((now - 20 * MINUTE) / 1000) } } },
  },
};

/** A drawing in place of a photo, because the real ones come from Slack. */
const photo = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 72 72"><rect width="72" height="72" fill="#5b8c7a"/><circle cx="36" cy="28" r="13" fill="#f3e3cf"/><path d="M10 72a26 24 0 0 1 52 0z" fill="#f3e3cf"/></svg>')}`;
const slackMessage = (minutes: number, author: string, text: string, more: Partial<Feed["messages"][number]> = {}): Feed["messages"][number] => ({
  ...{ ts: String((now - minutes * MINUTE) / 1000), author, text, photo: author === "me" ? photo : null },
  ...{ via: null, files: [], replies: 0, link: "https://example.com", ...more },
});
const slackMessages = [
  slackMessage(26 * 60, "도우미", "이번 주 장보기 목록을 정리했습니다.", { files: ["장보기.pdf"] }),
  slackMessage(24, "me", "<@B1|도우미> 내일 비 와?"),
  slackMessage(23, "me", "빨래해도 되는지도 알려 줘"),
  slackMessage(20, "도우미", "오후 3시부터 옵니다. `우산`을 챙기세요.\n빨래는 *오전* 에 하면 됩니다.", { replies: 2 }),
  slackMessage(12, "me", "표로 정리해 줘", { via: "Muse" }),
  slackMessage(8, "도우미", "```\n06시  맑음  4도\n15시  비    7도\n```"),
];

const seenAt = (minutes: number) => {
  const at = new Date(now - minutes * MINUTE);
  const two = (part: number) => String(part).padStart(2, "0");
  return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} ${two(at.getHours())}:${two(at.getMinutes())}`;
};
const kakao: KakaoView = {
  enabled: true,
  rooms: ["다라", "주말 등산"],
  all: null,
  problem: null,
  room_open: false,
  seen: [
    { name: "주말 등산", last: "저는 김밥 싸 갈게요", time: "오후 2:10", unread: "2" },
    { name: "다라", last: "좋아 7시에 봐", time: "오후 1:42", unread: "" },
  ],
  heard: [
    {
      room: "주말 등산",
      messages: [
        { by: null, text: "이번 주 토요일 어때요?", time: "어제", seen: seenAt(26 * 60) },
        { by: "마바", text: "토요일 아침 8시에 입구에서 만나요.\n비 오면 일요일로 미뤄요.", time: "", seen: seenAt(16) },
        { by: "마바", text: "물은 각자 챙겨 오세요", time: "", seen: seenAt(15) },
        { by: null, text: "네, 8시에 갈게요", time: "", seen: seenAt(12) },
        { by: "사아", text: "저는 김밥 싸 갈게요", time: "", seen: seenAt(9) },
      ],
    },
    { room: "다라", messages: [{ by: "다라", text: "좋아 7시에 봐", time: "", seen: seenAt(40) }] },
  ],
};

const bot: Bot = {
  id: "b1",
  name: "문서 다듬는 봇",
  description: "글의 맞춤법과 말투를 고칩니다",
  instructions: "짧고 쉬운 문장으로 고칩니다.",
  choice: null,
  mode: "change",
  review: true,
  limits: { commands: ["git push"], files: [".env"], no_web: true, rules: [], max_turns: 20 },
  hooks: [{ on: "after_tool", tools: "Edit", run: "npm run lint" }],
  max_minutes: 30,
  knows: { documents: ["요리"], skills: ["글다듬기"], remembers: true },
  mcp: [{ name: "notes", tools: ["search"] }],
  ignored: [],
};

const resting: Bot = { ...bot, id: "b2", name: "코드 검토자", description: "바뀐 코드에서 버그와 빠진 경우를 찾습니다", choice: claude, mode: "ask", paused: true };

const golden: Golden = {
  folder: PROJECT,
  level: "med",
  judge: { agent: "codex", model: "", effort: "" },
  examples: [
    { ...newExample("e1"), prompt: "안내문의 맞춤법을 고쳐 주세요: 내일 뵈요", expected: "내일 봬요", excludes: ["뵈요"] },
    { ...newExample("e2"), prompt: "회의 알림을 부드러운 말투로 바꿔 주세요: 3시까지 오세요", criteria: ["시각 3시가 그대로 있다", "명령하는 말투가 아니다"] },
    { ...newExample("e3"), prompt: "이 문단을 두 문장으로 줄여 주세요", expected: "행사는 토요일에 열립니다. 비가 오면 실내로 옮깁니다.", criteria: ["두 문장이다"] },
    { ...newExample("e4"), prompt: "README의 띄어쓰기를 고쳐 주세요", includes: ["README"], check: "npm run lint" },
  ],
};
const mark = (by: Mark["by"], what: string, passed: boolean | null, reason = "", own: boolean | null = null): Mark => ({ by, what, passed, reason, own });
const trialOf = (index: number, answer: string, marks: Mark[]): Trial => ({
  example: golden.examples[index], state: "done", attempt: `a-e${index}`, answer, changes: null, error: null, ms: 40_000 + index * 9000, marks,
});
const evaluated = (id: string, begun: number, model: string, instructions: string, trials: Trial[]): Evaluation => ({
  id, bot: { ...bot, instructions }, choice: { agent: "claude", model, effort: "" }, judge: golden.judge, folder: PROJECT,
  begun, ended: begun + 6 * MINUTE, stopped: false, problem: null, trials,
});
const spelled = trialOf(0, "내일 봬요", [mark("excludes", "뵈요", true), mark("expected", "", true, "기대 답과 같은 문장입니다.", true)]);
const evaluations: Evaluation[] = [
  evaluated("g2", now - 20 * MINUTE, "sonnet", bot.instructions, [
    spelled,
    trialOf(1, "3시까지 와 주시면 고맙겠습니다.", [
      mark("judge", "시각 3시가 그대로 있다", true, "답에 ‘3시까지’가 있습니다."),
      mark("judge", "명령하는 말투가 아니다", true, "‘와 주시면 고맙겠습니다’는 부탁하는 말투입니다."),
    ]),
    trialOf(2, "행사는 토요일입니다. 우천 시 실내에서 합니다. 문의는 전화로 주세요.", [
      mark("expected", "", true, "토요일에 열리고 비가 오면 실내로 옮긴다는 내용이 모두 있습니다."),
      mark("judge", "두 문장이다", false, "문의를 덧붙여 세 문장입니다."),
    ]),
    trialOf(3, "README의 띄어쓰기 네 곳을 고쳤습니다.", [mark("includes", "README", true), mark("command", "npm run lint", true)]),
  ]),
  evaluated("g1", now - 26 * HOUR, "haiku", "글을 고칩니다.", [
    spelled,
    trialOf(1, "3시까지 꼭 오세요.", [
      mark("judge", "시각 3시가 그대로 있다", true, "답에 ‘3시까지’가 있습니다."),
      mark("judge", "명령하는 말투가 아니다", false, "‘꼭 오세요’는 시키는 말투입니다."),
    ]),
    trialOf(2, "행사는 토요일에 합니다. 비가 오면 실내에서 합니다.", [
      mark("expected", "", true, "핵심 두 가지가 모두 있습니다."),
      mark("judge", "두 문장이다", true, "두 문장입니다."),
    ]),
    trialOf(3, "README를 고쳤습니다.", [mark("includes", "README", true), mark("command", "npm run lint", false, "exit 1")]),
  ]),
];
const summaryOf = ({ trials, ...rest }: Evaluation): Summary => {
  const count = (wanted: string) => trials.filter((trial) => verdictOf(trial) === wanted).length;
  return { ...rest, total: trials.length, passed: count("pass"), failed: count("fail"), over: trials.length };
};

const schedules: ScheduleRow[] = [
  {
    id: "sc1",
    name: "아침 정리",
    enabled: true,
    cron: "0 9 * * 1-5",
    run_at: null,
    next_run_at: now + 9 * HOUR,
    definition: { workflow: "deskweave-ask", inputs: { folder: PROJECT, prompt: "어제 바뀐 것을 정리해 주세요." }, cron: "0 9 * * 1-5" },
    recent_runs: [{ status: "started", mission_id: "m3", mission_status: "succeeded", error: null, started_at: now - 15 * HOUR }],
  },
];

const attention: Snapshot = {
  items: [
    {
      id: "terminal:w1:p1",
      turn: "answer",
      agent: "Claude Code",
      title: "블로그 글 다듬기",
      detail: "이 명령을 실행할까요?\n  npm run build",
      since: now - 9 * MINUTE,
      open: { kind: "terminal", params: { terminal: "w1:p1" } },
    },
  ],
  errors: [],
};

const documents: Record<Source, Record<string, string>> = {
  brain: {
    "시작하기.md": "# 시작하기\n\n[된장찌개](요리/찌개/된장찌개.md)부터 봅니다.\n",
    "집/장보기.md": "# 장보기\n\n- 쌀\n- 두부\n",
    "집/청소 순서.md": "# 청소 순서\n",
    "요리/찌개/된장찌개.md": "# 된장찌개\n\n재료를 먼저 손질합니다.\n\n1. 육수를 냅니다.\n2. `된장`을 풉니다.\n",
    "요리/찌개/김치찌개.md": "# 김치찌개\n",
    "요리/양념 비율을 적어 둔 아주 긴 이름의 메모.md": "# 양념 비율\n",
    "여행/2026/짐 목록.md": "# 짐 목록\n",
  },
  artifacts: { "검색 속도 개선 t000001 v2.md": RESULT },
};
const onGitHub = (number: number, title: string, hours: number, more: object = {}) => ({
  title,
  url: `https://github.com/example/recipes/pull/${number}`,
  repo: "example/recipes",
  number,
  draft: false,
  author: "gana",
  labels: [] as string[],
  comments: 0,
  updatedAt: new Date(now - hours * HOUR).toISOString(),
  ...more,
});
const listed = (items: ReturnType<typeof onGitHub>[], total = items.length) => ({ total, incomplete: false, items });

type Answer = (args: Record<string, unknown>) => unknown;
/** Lets the compiler compare an answer with the app's own type. */
const driveFiles: DriveFile[] = [
  { id: "f1", name: "요리", mime: "application/vnd.google-apps.folder", modified: "2026-12-24T09:00:00Z", link: "https://example.com", folder: true, editable: false },
  { id: "f2", name: "된장찌개.md", mime: "text/markdown", modified: "2026-12-24T08:00:00Z", link: "https://example.com", folder: false, editable: true },
];

const is = <T>(value: T) => () => value;

/** By the name of the command. One that is missing fails in the page, as a command of the core can. */
export const answers: Record<string, Answer> = {
  space_info: ({ space }) => spaces[String(space)],
  "plugin:app|version": is("0.0.1"),
  account_status: is(accounts),
  account_connections: is({ antigravity: { state: "missing" }, shared: [] }),
  agent_models: is({ claude: [], codex: [], agy: [] }),
  attention: is(attention),
  chat_open: is(chat),
  chat_assistants: is<Assistants>({ secretary: claude, lead: claude, balance: true, line: 15 }),
  chat_memory: is<Memory>({
    digest: {
      gist: "요리 앱의 검색을 빠르게 만들고 있습니다.",
      notes: [{ id: "n1", kind: "decision", text: "색인은 저장할 때마다 새로 만듭니다.", quote: "저장할 때마다 해 줘", turn: "c1" }],
      closed: [],
      at: 0,
    },
    summarised: 4, verbatim: 6,
    verbatim_from: null,
    left_out: 0,
    problem: null,
  }),
  work_listing: is([]),
  workflow_library: is({ workflows: [workflow], levels }),
  workflow_questions: is<{ interactions: Question[] }>({ interactions: [] }),
  workflow_proposals: is([]),
  workflow_run_detail: is(run),
  workflow_runs: is({ missions: missions.slice(0, 1) }),
  joined_library: is([]),
  bots: is({ bots: [bot, resting], problems: [] }),
  bot_skills: is<Skill[]>([
    { name: "글다듬기", description: "한국어 글의 맞춤법과 띄어쓰기를 확인할 때" },
    { name: "표만들기", description: "흩어진 숫자를 표로 정리할 때" },
  ]),
  bot_servers: is(["notes", "calendar"]),
  bot_memory: is("- 제목에는 마침표를 찍지 않는다\n- 재료의 양은 숟가락으로 적는다\n"),
  golden: is(golden),
  golden_runs: is(evaluations.map(summaryOf)),
  golden_run: ({ id }) => evaluations.find((evaluation) => evaluation.id === id),
  bot_records: is<BotRecord[]>([{ bot: "b1", done: 12, failed: 1, average_ms: 4 * MINUTE + 20_000, last: now - 2 * HOUR }]),
  evoroute_start: is<EngineStatus>({ state: "running", address: "127.0.0.1", version: "0.0.1" }),
  evoroute_missions: is({ missions }),
  evoroute_mission: is(missionDetail),
  evoroute_agents: is({ agents: [] }),
  evoroute_attempt: ({ id }) => ({
    attempt: { provider_usage: { usage: { input_tokens: id === "a-n1" ? 41_200 : 12_800, output_tokens: 3_100, cache_read_input_tokens: 380_000 } } },
    final_output: { text: "쓰지 않는 의존성이 두 개 있습니다.", truncated: false },
  }),
  evoroute_log: is({ text: LOG }),
  schedules: is<{ schedules: ScheduleRow[]; workflows: WorkflowRow[] }>({ schedules, workflows: [] }),
  list_terminals: is([
    { terminal: "w1:p1", program: "claude" },
    { terminal: "w1:p2", program: "npm" },
    { terminal: "w1:p3", program: null },
    { terminal: "studio/w1:p1", program: "claude" },
  ]),
  open_terminal: ({ terminal = "w1:p4", onEvent }) => {
    const text = "$ npm test\r\n\r\n\x1b[32m✔\x1b[0m 색인을 한 번만 만듭니다\r\n\x1b[32m✔\x1b[0m 빈 검색어는 찾지 않습니다\r\n\r\n$ ";
    const bytes = String.fromCharCode(...new TextEncoder().encode(text));
    setTimeout(() => (onEvent as Channel<string>).onmessage(JSON.stringify({ type: "terminal.frame", bytes: btoa(bytes) })));
    return { view: 1, terminal };
  },
  send_terminal: is(null),
  leave_terminal: is(null),
  // As if something still ran in the first two, so that closing one asks.
  close_terminal: ({ terminal, force }) => (force ? null : ({ "w1:p1": "claude", "w1:p2": "npm" }[terminal as string] ?? null)),
  list_projects: is([PROJECT]),
  project_changes: is({ folder: PROJECT, branch: "faster-search", since: "commit", choices: ["commit"], files, truncated: false }),
  file_patch: is({ text: PATCH, truncated: false }),
  task_changes: is({ files, truncated: false }),
  task_patch: is({ text: PATCH, truncated: false }),
  task_versions: is(versions),
  task_publish_place: is<Place>({ repo: "example/recipes", branch: "main", shared: true, base: "main", ahead: 0, suggested: "deskweave/t000004", connected: false }),
  task_pull: is<PullState>({
    ended: null,
    checks: [
      { name: "macOS", state: "failed", url: "https://github.com/example/recipes/actions/runs/1" },
      { name: "Linux", state: "done", url: null },
      { name: "배포 미리보기", state: "running", url: null },
    ],
  }),
  past_works: is(found),
  past_work: is(past),
  list_documents: ({ source }) => ({
    root: source === "brain" ? "/Users/me/Documents/노트" : "/Users/me/Deskweave/personal/artifacts",
    folders: source === "brain" ? ["집", "요리", "요리/찌개", "여행", "여행/2026", "사진"] : [],
    entries: Object.keys(documents[source as Source]).map((path, index) => ({ path, modified_ms: now - index * HOUR })),
    truncated: false,
  }),
  read_document: ({ source, path }) => documents[source as Source][String(path)] ?? "",
  // Chosen and connected in the personal window only, so that both can be seen.
  sync_status: ({ space }) => (space === "work" ? null : "https://github.com/me/notes.git"),
  brain_folder: ({ space }): Brain =>
    space === "work"
      ? { folder: "/Users/me/Deskweave/work/second-brain", chosen: false, missing: false }
      : { folder: "/Users/me/Documents/노트", chosen: true, missing: false },
  pick_brain_folder: is("/Users/me/Documents/회의록"),
  check_brain_folder: ({ folder, space }): Change => ({
    folder: String(folder ?? `/Users/me/Deskweave/${space}/second-brain`),
    terminals: 2,
    programs: ["claude"],
  }),
  github_inbox: is({
    state: "ready",
    login: "me",
    reviewRequests: listed([
      onGitHub(7, "검색 색인 추가", 3, { labels: ["search", "performance"], comments: 4 }),
      onGitHub(12, "사진을 올릴 때 크기 줄이기", 26, { author: "lama", repo: "example/photo-uploader" }),
      onGitHub(5, "즐겨찾기 화면에서 글이 두 번 보이는 문제 고치기", 24 * 9, { labels: ["bug"], comments: 11 }),
    ]),
    myPulls: listed([onGitHub(9, "레시피 인쇄 화면", 1, { author: "me", draft: true })]),
    assignedIssues: listed([]),
  }),
  slack_settings: is(slack),
  slack_invited_channels: is(slack.channels),
  slack_posters: is([{ id: "B1", name: "도우미" }, { id: "B2", name: "기록 봇" }]),
  slack_messages: is<Feed>({ messages: slackMessages, hasMore: false }),
  slack_replies: is([slackMessage(18, "me", "고마워"), slackMessage(17, "도우미", "우산은 현관에 있습니다.")]),
  // Connected in the work window only, so that both can be seen.
  drive_status: ({ space }): DriveStatus => (space === "work" ? { known: true, account: "me@example.com" } : { known: false, account: null }),
  drive_list: is<{ files: DriveFile[]; more: boolean }>({ files: driveFiles, more: true }),
  drive_read: is<{ file: DriveFile; text: string }>({ file: driveFiles[1], text: "# 된장찌개\n\n`된장` 두 숟가락을 풉니다." }),
  // Turned off in the preview by its own button.
  kakao_view: is(kakao),
  kakao_enable: is<KakaoView>({ ...kakao, enabled: false }),
  device_view: is<DeviceView>({ state: "off", problem: null, size: [1080, 2400], busy: false }),
  // Not installed yet in the work window, so that both can be seen.
  browser_view: ({ space }): BrowserView =>
    space === "work"
      ? { on: false, sites: [], asked: [], lightpanda: false, chrome: true, window: { state: "closed" }, problem: null }
      : {
          on: true,
          sites: [{ host: "example.com", since: 0 }],
          asked: [{ host: "shop.example", url: "https://shop.example/login", reason: "지난달 주문 내역을 읽으려고 합니다.", since: 0 }],
          lightpanda: true,
          chrome: true,
          window: { state: "closed" },
          problem: null,
        },
  // Connected in the personal window only, so that both can be seen.
  machine_view: ({ space }): MachineView =>
    space === "work"
      ? { machine: null, state: "off", problem: null, warnings: [], herdr: false, hosts: ["studio", "mini"] }
      : { machine: { host: "studio", work: true, ports: [3000] }, state: "connected", problem: null, warnings: [], herdr: true, hosts: ["studio"] },
  network: is<Network>({ proxy: "", direct: "" }),
  network_check: is<Reached[]>([
    { name: "Claude", problem: null },
    { name: "Slack", problem: "timeout: global" },
  ]),
  general: is({ language: "system", awake: "off" }),
  login_item: is(false),
  preferences: is<Preferences>({
    notices: { answer: true, done: true, stuck: true, sound: false, quiet: { from: 22 * 60, to: 8 * 60 } },
    runs_per_hour: 20,
  }),
  instructions: is("답은 한국어로 짧게 씁니다."),
  background_work: is({ terminals: 1, programs: ["claude"], engine: true, working: 1, scheduled: true }),
  storage_use: is({ cache: 4e8, artifacts: 2e6, brain: 8e5, records: 5e6, engine: 1.2e9 }),
};
