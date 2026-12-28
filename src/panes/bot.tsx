import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { type Bot, givable, type Hook, type Knowledge, type McpServer, type Moment, MOMENTS, MOST_NAME, needsClaude, newBot, NOTHING, type Skill, summaries, tidy } from "../bots/model.ts";
import { deleteBot, saveBot, useBots } from "../bots/store.ts";
import { describeGolden, type Golden, type Summary } from "../golden/model.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { MoreMenu } from "../popover.tsx";
import { ChoicePicker } from "../workflows/ChoicePicker.tsx";
import { AGENT_NAMES, type Mode } from "./agents-model.ts";
import "../bots/bots.css";

interface Params {
  bot: string;
  /** Changes that are not saved yet. */
  draft: Bot | null;
}

/** What a bot is told, which model it runs on and what it may not do. */
function BotPane({ space, params, setParams, setTitle, open, notify }: PaneProps<Params>) {
  const { bots } = useBots();
  const [draft, setDraft] = useState<Bot | null>(params.draft ?? null);
  const [saving, setSaving] = useState(false);
  const [removing, setRemoving] = useState(false);
  /** A deleted bot must not look like a new one. */
  const [gone, setGone] = useState(false);
  const [error, setError] = useState("");
  const saved = bots?.find(({ id }) => id === params.bot);
  const bot = draft ?? saved ?? newBot(params.bot ?? "");
  useEffect(() => setTitle(bot.name || "새 봇"), [setTitle, bot.name]);

  if (!bots) return <p className="empty">불러오는 중입니다…</p>;
  if (!params.bot || gone) return <p className="empty">왼쪽에서 봇을 고르거나 +를 눌러 새로 만드세요.</p>;

  const change = (part: Partial<Bot>) => setDraft({ ...bot, ...part });
  const limit = (part: Partial<Bot["limits"]>) => change({ limits: { ...bot.limits, ...part } });
  const know = (part: Partial<Knowledge>) => {
    const knows = { ...NOTHING, ...bot.knows, ...part };
    change({ knows: knows.documents.length > 0 || knows.skills.length > 0 || knows.remembers ? knows : undefined });
  };
  const set = summaries(bot);
  const changeHook = (index: number, part: Partial<Hook>) =>
    change({ hooks: bot.hooks.map((hook, other) => (other === index ? { ...hook, ...part } : hook)) });
  const act = async (action: () => Promise<void>) => {
    setSaving(true);
    setError("");
    try {
      await action();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  };
  const save = (event: FormEvent) => {
    event.preventDefault();
    void act(async () => {
      // It may have been set to rest since the draft was begun.
      const problem = await saveBot({ ...tidy(bot), paused: saved?.paused });
      setDraft(null);
      setParams({ draft: null });
      notify(problem ? `저장했지만 이 봇을 쓰는 워크플로우에 아직 반영하지 못했습니다. ${problem}` : "");
    });
  };
  const remove = () =>
    act(async () => {
      if (saved) await deleteBot(bot.id);
      setDraft(null);
      setParams({ bot: "", draft: null });
      setGone(true);
    });
  const other = bot.choice && bot.choice.agent !== "claude" ? AGENT_NAMES[bot.choice.agent] : "";

  return (
    <form className="page" onSubmit={save} onBlur={() => draft && setParams({ draft })}>
      <header className="bar">
        <h2 className="bar-title">{bot.name || "새 봇"}</h2>
        {saved?.paused && <span className="tag">쉬는 중</span>}
        {saved && (
          <button type="button" onClick={() => open("golden", { bot: bot.id })}>
            평가
          </button>
        )}
        <button disabled={saving || (!draft && saved !== undefined)}>{!saved ? "만들기" : draft ? "저장" : "저장됨"}</button>
        {saved && (
          <MoreMenu title="봇 메뉴">
            <button type="button" onClick={() => setRemoving(true)}>
              봇 삭제
            </button>
          </MoreMenu>
        )}
      </header>
      {removing && (
        <div className="note bot-asks" role="alertdialog" aria-label="봇 삭제">
          <span>이 봇을 삭제할까요? 골든셋과 평가 기록도 지워지고, 되돌릴 수 없습니다. 지난 작업의 결과는 남습니다.</span>
          <button type="button" disabled={saving} onClick={remove}>
            봇 삭제
          </button>
          <button type="button" autoFocus onClick={() => setRemoving(false)}>
            취소
          </button>
        </div>
      )}
      {error && (
        <p className="error bot-asks" role="alert">
          {error}
        </p>
      )}
      <div className="page-body bot-form">
        <section>
          <label>
            이름
            <input value={bot.name} maxLength={MOST_NAME} placeholder="예: 코드 검토자" onChange={(event) => change({ name: event.target.value })} />
          </label>
          <label>
            맡길 일
            <input
              value={bot.description}
              placeholder="예: 바뀐 코드에서 버그와 빠진 경우를 찾을 때"
              onChange={(event) => change({ description: event.target.value })}
            />
            <small>비서와 리드가 이것을 보고 이 봇에게 맡길지 정합니다. 비서에게 봇 이름을 말해서 맡겨도 됩니다.</small>
          </label>
          <label>
            지시문
            <textarea
              rows={8}
              value={bot.instructions}
              placeholder="역할, 일하는 순서, 말투, 지킬 규칙, 결과 형식을 적어 주세요"
              onChange={(event) => change({ instructions: event.target.value })}
            />
          </label>
          <label>
            모델
            <select
              value={bot.choice ? "own" : ""}
              onChange={(event) => change({ choice: event.target.value ? { agent: "claude", model: "", effort: "" } : null })}
            >
              <option value="">일의 난이도에 따라</option>
              <option value="own">직접 지정</option>
            </select>
          </label>
          {bot.choice && <ChoicePicker label="봇" space={space.id} mode={bot.mode} choice={bot.choice} onChange={(choice) => change({ choice })} />}
        </section>

        <Fold name="참고 문서와 기억" set={set.knowledge} open={other === AGENT_NAMES.agy && !!bot.knows}>
          <Documents chosen={bot.knows?.documents ?? []} onChange={(documents) => know({ documents })} />
          <label className="bot-check">
            <input type="checkbox" checked={bot.knows?.remembers ?? false} onChange={(event) => know({ remembers: event.target.checked })} />
            일하며 알게 된 것을 기억하기
          </label>
          <small>봇이 답 끝에 적은 사실을 앱이 모아 두고, 다음 일을 시작할 때 읽게 합니다. 50줄까지 남기고 오래된 것부터 지웁니다.</small>
          {saved?.knows?.remembers && <Memory id={bot.id} />}
          {other === AGENT_NAMES.agy && bot.knows && <NotOnAntigravity />}
        </Fold>

        <Fold name="스킬" set={set.skills}>
          <Skills space={space.root} chosen={bot.knows?.skills ?? []} onChange={(skills) => know({ skills })} />
        </Fold>

        <Fold name="MCP" set={set.mcp} open={other !== "" && !!bot.mcp}>
          {other && bot.mcp && (
            <p className="error" role="alert">
              {other}는 봇의 MCP를 쓰지 못합니다. Claude Code를 고르거나 이 설정을 비워 주세요.
            </p>
          )}
          <Servers mode={bot.mode} chosen={bot.mcp ?? []} onChange={(mcp) => change({ mcp: mcp.length > 0 ? mcp : undefined })} />
        </Fold>

        <Fold name="가드레일" set={set.guardrails} open={other !== "" && needsClaude(bot)}>
          <p>지시문과 달리 봇이 어길 수 없습니다. 막힌 일을 세 번 시도하면 그 작업은 실패로 끝납니다.</p>
          {other && needsClaude(bot) && (
            <p className="error" role="alert">
              {other}는 막을 것, 최대 차례 수, 훅을 지키지 못합니다. Claude Code를 고르거나 이 설정을 비워 주세요.
            </p>
          )}
          <label>
            권한
            <select value={bot.mode} onChange={(event) => change({ mode: event.target.value as Mode })}>
              <option value="ask">읽기만</option>
              <option value="change">복제본에서 수정까지</option>
            </select>
          </label>
          <div className="bot-pair">
            <Lines label="막을 명령" placeholder={"git commit\nnpm publish"} lines={bot.limits.commands} onChange={(commands) => limit({ commands })}>
              한 줄에 하나씩. 이렇게 시작하는 명령을 막습니다.
            </Lines>
            <Lines label="막을 파일" placeholder={".env\nsecrets/**"} lines={bot.limits.files} onChange={(files) => limit({ files })}>
              한 줄에 하나씩, 작업 폴더 기준. 봇의 도구로 읽고 고치는 것을 막습니다.
            </Lines>
            <Count label="최대 차례 수" most={1000} empty="제한 없음" value={bot.limits.max_turns} onChange={(max_turns) => limit({ max_turns })} />
            <Count label="최대 시간(분)" most={60} empty="60" value={bot.max_minutes} onChange={(max_minutes) => change({ max_minutes })} />
          </div>
          <label className="bot-check">
            <input type="checkbox" checked={bot.limits.no_web} onChange={(event) => limit({ no_web: event.target.checked })} />
            웹 검색과 웹 페이지 읽기 막기
          </label>
          <label className="bot-check">
            <input type="checkbox" checked={bot.review} onChange={(event) => change({ review: event.target.checked })} />
            결과를 내가 승인하면 다음으로
          </label>
          {bot.limits.rules.length > 0 && <p>파일에 적힌 다른 규칙도 지킵니다: {bot.limits.rules.join(", ")}</p>}
        </Fold>

        <Fold name="훅" set={set.hooks}>
          <p>
            정한 순간에 명령을 실행합니다. 봇과 같은 폴더와 제한 안에서 돌고, 무슨 일인지는 표준 입력의 JSON으로 받습니다. 명령이 2로 끝나면
            쓰기 전에는 그 도구를 막고, 끝낼 때는 일을 이어 가게 합니다. 이때 표준 오류에 쓴 글이 봇에게 전달됩니다.
          </p>
          {bot.hooks.map((hook, index) => (
            <div key={index} className="bot-hook">
              <select aria-label="언제" value={hook.on} onChange={(event) => changeHook(index, { on: event.target.value as Moment })}>
                {Object.entries(MOMENTS).map(([moment, name]) => (
                  <option key={moment} value={moment}>
                    {name}
                  </option>
                ))}
              </select>
              {hook.on !== "stop" && (
                <input
                  aria-label="도구"
                  placeholder="모든 도구"
                  title="도구 이름. 여러 개는 Edit|Write처럼 적습니다."
                  value={hook.tools}
                  spellCheck={false}
                  autoCapitalize="off"
                  onChange={(event) => changeHook(index, { tools: event.target.value })}
                />
              )}
              <input
                aria-label="명령"
                className="bot-command"
                placeholder="예: npm test >&2 || exit 2"
                value={hook.run}
                spellCheck={false}
                autoCapitalize="off"
                onChange={(event) => changeHook(index, { run: event.target.value })}
              />
              <button type="button" onClick={() => change({ hooks: bot.hooks.filter((_, other) => other !== index) })}>
                빼기
              </button>
            </div>
          ))}
          <button type="button" onClick={() => change({ hooks: [...bot.hooks, { on: "before_tool", tools: "", run: "" }] })}>
            훅 추가
          </button>
        </Fold>

        {saved && <Evaluations bot={bot.id} open={open} />}

        {bot.ignored.length > 0 && (
          <p>봇 파일의 이 항목은 아직 적용하지 않습니다. 지우지 않고 그대로 둡니다: {bot.ignored.join(", ")}</p>
        )}
      </div>
    </form>
  );
}

/** How the bot did on its golden set. Everything else about that has a pane of its own. */
function Evaluations({ bot, open }: { bot: string } & Pick<PaneProps, "open">) {
  const [set, setSet] = useState("");
  useEffect(() => {
    Promise.all([invoke<Golden>("golden", { bot }), invoke<Summary[]>("golden_runs", { bot })]).then(
      ([{ examples }, runs]) => setSet(describeGolden(examples.length, runs)),
      (cause) => setSet(String(cause)),
    );
  }, [bot]);
  return (
    <Fold name="골든셋 평가" set={set}>
      <p>예제와 기대 답을 정해 두고 봇에게 풀게 해 채점합니다. 지시문이나 모델을 바꾼 뒤 나아졌는지 비교할 수 있습니다.</p>
      <button type="button" onClick={() => open("golden", { bot })}>
        골든셋 열기
      </button>
    </Fold>
  );
}

interface FoldProps {
  name: string;
  /** What is set in it, in a few words. */
  set: string;
  /** Whether it shows something that has to be put right. */
  open?: boolean;
  children: ReactNode;
}

function Fold({ name, set, open, children }: FoldProps) {
  return (
    // Left alone unless `open` is true, so that the user's own click counts.
    <details className="fold" open={open || undefined}>
      <summary>
        {name} <small>{set}</small>
      </summary>
      <section>{children}</section>
    </details>
  );
}

const NotOnAntigravity = () => (
  <p className="error" role="alert">
    Antigravity는 참고 문서, 스킬, 기억을 쓰지 못합니다. 다른 에이전트를 고르거나 이 설정을 비워 주세요.
  </p>
);

interface ChosenProps {
  chosen: string[];
  onChange(chosen: string[]): void;
}

function Documents({ chosen, onChange }: ChosenProps) {
  const [paths, setPaths] = useState<string[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    invoke<{ entries: { path: string }[] }>("list_documents", { source: "brain" }).then(
      ({ entries }) => setPaths(entries.map(({ path }) => path)),
      (cause) => setError(String(cause)),
    );
  }, []);
  const { folders, files } = givable(paths ?? []);
  const known = new Set([...folders, ...files]);
  const options = (list: string[]) =>
    list
      .filter((path) => !chosen.includes(path))
      .map((path) => (
        <option key={path} value={path}>
          {path}
        </option>
      ));
  return (
    <>
      <label>
        참고 문서
        <select value="" disabled={!paths} onChange={(event) => onChange([...chosen, event.target.value])}>
          <option value="">second brain에서 고르기</option>
          <optgroup label="폴더">{options(folders)}</optgroup>
          <optgroup label="문서">{options(files)}</optgroup>
        </select>
        <small>봇이 일할 때마다 그때의 내용을 읽습니다. 폴더를 고르면 그 안의 문서를 모두 읽을 수 있습니다. 고치지는 못합니다.</small>
      </label>
      {chosen.map((path) => (
        <div key={path} className="bot-chosen">
          <span>
            {path}
            {folders.includes(path) && "/"}
          </span>
          {paths && !known.has(path) && <span className="error">찾을 수 없음</span>}
          <button type="button" aria-label={`${path} 빼기`} onClick={() => onChange(chosen.filter((other) => other !== path))}>
            빼기
          </button>
        </div>
      ))}
      {error && <p className="error">{error}</p>}
    </>
  );
}

function Skills({ space, chosen, onChange }: ChosenProps & { space: string }) {
  const [skills, setSkills] = useState<Skill[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    invoke<Skill[]>("bot_skills").then(setSkills, (cause) => setError(String(cause)));
  }, []);
  const gone = skills ? chosen.filter((name) => !skills.some((skill) => skill.name === name)) : [];
  const listed = [...(skills ?? []), ...gone.map((name) => ({ name, description: "" }))];
  return (
    <>
      <p>
        이 창의 Claude Code에 설치한 스킬입니다. <code>{space}/accounts/claude/skills</code>에 폴더를 넣으면 여기에 나옵니다. 고른 스킬만
        봇에게 알려 줍니다. 스킬이 시키는 일도 봇의 권한과 가드레일 안에서만 됩니다.
      </p>
      {skills?.length === 0 && <p>아직 설치한 스킬이 없습니다.</p>}
      {listed.map(({ name, description }) => (
        <label key={name} className="bot-check bot-skill">
          <input
            type="checkbox"
            checked={chosen.includes(name)}
            onChange={(event) => onChange(event.target.checked ? [...chosen, name] : chosen.filter((other) => other !== name))}
          />
          <span>
            {name} {gone.includes(name) ? <small className="error">찾을 수 없음</small> : <small>{description}</small>}
          </span>
        </label>
      ))}
      {error && <p className="error">{error}</p>}
    </>
  );
}

interface ServersProps {
  mode: Mode;
  chosen: McpServer[];
  onChange(chosen: McpServer[]): void;
}

function Servers({ mode, chosen, onChange }: ServersProps) {
  const [servers, setServers] = useState<string[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    invoke<string[]>("bot_servers").then(setServers, (cause) => setError(String(cause)));
  }, []);
  const names = [...new Set([...(servers ?? []), ...chosen.map(({ name }) => name)])];
  return (
    <>
      <p>
        이 창의 Claude Code에 등록한 서버입니다. 이 창의 터미널에서 <code>claude mcp add --scope user</code>로 더합니다. 고른 서버만 켜고, 적은
        도구는 묻지 않고 씁니다. 글을 보내거나 지우는 도구는 꼭 필요할 때만 적어 주세요.
      </p>
      {servers?.length === 0 && <p>아직 등록한 서버가 없습니다.</p>}
      {names.map((name) => {
        const server = chosen.find((other) => other.name === name);
        return (
          <div key={name} className="bot-server">
            <label className="bot-check">
              <input
                type="checkbox"
                checked={!!server}
                onChange={(event) => onChange(event.target.checked ? [...chosen, { name, tools: [] }] : chosen.filter((other) => other !== server))}
              />
              {name}
              {servers && !servers.includes(name) && <small className="error">찾을 수 없음</small>}
            </label>
            {server && (
              <Lines
                label={`${name}에서 쓸 도구`}
                placeholder={"search\nread_page"}
                lines={server.tools}
                onChange={(tools) => onChange(chosen.map((other) => (other === server ? { name, tools } : other)))}
              >
                한 줄에 하나씩. 이름은 터미널의 Claude Code에서 <code>/mcp</code>로 봅니다.{" "}
                {mode === "ask" ? "비우면 서버가 읽기 전용이라고 밝힌 도구를 모두 씁니다." : "수정까지 하는 봇은 꼭 적어야 합니다."}
              </Lines>
            )}
          </div>
        );
      })}
      {error && <p className="error">{error}</p>}
    </>
  );
}

/** What the bot has noted so far. Saved by itself, because the bot adds to it meanwhile. */
function Memory({ id }: { id: string }) {
  const [saved, setSaved] = useState<string>();
  const [text, setText] = useState("");
  const [status, setStatus] = useState("");
  const load = () =>
    invoke<string>("bot_memory", { id }).then(
      (found) => {
        setSaved(found);
        setText(found);
        setStatus("");
      },
      (cause) => setStatus(String(cause)),
    );
  useEffect(() => void load(), [id]);
  const save = async () => {
    try {
      await invoke("bot_memory_save", { id, before: saved, text });
      setSaved(text);
      setStatus("저장했습니다.");
    } catch (cause) {
      setStatus(String(cause));
    }
  };
  return (
    <>
      <label>
        지금까지 기억한 것
        <textarea
          rows={5}
          value={text}
          disabled={saved === undefined}
          placeholder="아직 없습니다. 직접 적어도 됩니다."
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <div className="bot-chosen">
        <button type="button" disabled={saved === undefined || text === saved} onClick={save}>
          기억 저장
        </button>
        <button type="button" onClick={load}>
          다시 읽기
        </button>
        <span role="status">{status}</span>
      </div>
    </>
  );
}

interface LinesProps {
  label: string;
  placeholder: string;
  lines: string[];
  onChange(lines: string[]): void;
  children: ReactNode;
}

function Lines({ label, placeholder, lines, onChange, children }: LinesProps) {
  return (
    <label>
      {label}
      <textarea
        rows={3}
        value={lines.join("\n")}
        placeholder={placeholder}
        spellCheck={false}
        autoCapitalize="off"
        onChange={(event) => onChange(event.target.value === "" ? [] : event.target.value.split("\n"))}
      />
      <small>{children}</small>
    </label>
  );
}

interface CountProps {
  label: string;
  most: number;
  /** Shown while it is empty. */
  empty: string;
  value: number | null;
  onChange(value: number | null): void;
}

function Count({ label, most, empty, value, onChange }: CountProps) {
  return (
    <label>
      {label}
      <input
        type="number"
        min={1}
        max={most}
        step={1}
        placeholder={empty}
        value={value ?? ""}
        onChange={(event) => onChange(event.target.value === "" ? null : Math.round(event.target.valueAsNumber))}
      />
    </label>
  );
}

export default definePane<Params>({ title: "봇", key: "bot", listed: false, component: BotPane });
