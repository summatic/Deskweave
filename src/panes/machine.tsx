import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useState } from "react";
import { type Machine, type MachineView, newTerminalOn, portOf, STATE_TEXT } from "../machine/model.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import { Check } from "../settings/fields.tsx";
import "../machine/machine.css";

const REFRESH_MS = 1000;

function MachinePane({ space, visible, open }: PaneProps) {
  const [view, setView] = useState<MachineView>();
  const [error, setError] = useState("");
  // A new key asks for the view at once.
  const [asked, setAsked] = useState(0);

  usePolling(
    visible,
    String(asked),
    async (isCurrent) => {
      try {
        const next = await invoke<MachineView>("machine_view");
        if (isCurrent()) setView(next);
      } catch (reason) {
        if (isCurrent()) setError(String(reason));
      }
    },
    REFRESH_MS,
  );

  const run = async (command: string, args?: Record<string, unknown>) => {
    let failure = "";
    try {
      await invoke(command, args);
    } catch (reason) {
      failure = String(reason);
    }
    setError(failure);
    setAsked((count) => count + 1);
    return !failure;
  };
  const save = (machine: Machine) => run("machine_save", { machine });

  if (!view) return <div className="machine">{error && <p className="error">{error}</p>}</div>;
  const { machine } = view;
  return (
    <div className="machine">
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {!machine && (
        <>
          <p>
            다른 Mac이나 Linux 컴퓨터에 SSH로 연결합니다. 그 컴퓨터의 터미널은 앱을 닫거나 네트워크가 끊겨도 계속 실행되고, 다시
            연결하면 그대로 이어집니다.
          </p>
          <Connect hosts={view.hosts} onConnect={(host) => save({ host, work: false, ports: [] })} />
          <p className="muted">
            비밀번호 없이 SSH로 접속되고, 그 컴퓨터에 Herdr가 있어야 합니다. 이 앱의 폴더 차단은 그 컴퓨터에 닿지 않아서, 거기서 도는
            에이전트는 접속한 계정의 파일을 모두 볼 수 있습니다. 그래서 {space.title} 창에서 연결한 컴퓨터는 다른 창에서 쓸 수 없습니다.
          </p>
        </>
      )}
      {machine && (
        <>
          <div className="machine-head">
            <strong>{machine.host}</strong>
            <span className="muted">{STATE_TEXT[view.state]}</span>
          </div>
          {view.problem && <p className="error">{view.problem}</p>}
          {view.warnings.map((warning) => (
            <p key={warning} className="error">
              {warning}
            </p>
          ))}
          {view.state === "lost" && <button onClick={() => run("machine_retry")}>지금 다시 연결</button>}
          {view.state === "connected" &&
            (view.herdr ? (
              <button className="primary" onClick={() => open("terminal", { terminal: newTerminalOn(machine.host) })}>
                {machine.host} 터미널 열기
              </button>
            ) : (
              <p>터미널을 열려면 그 컴퓨터에 Herdr를 설치하고 다시 연결해 주세요. Mac에서는 `brew install herdr`입니다.</p>
            ))}
          <section>
            <h2>맡긴 일</h2>
            <Check
              checked={machine.work}
              onChange={(work) => void save({ ...machine, work })}
              hint="맡긴 작업과 워크플로우를 이 Mac 대신 거기서 돌립니다. 그 컴퓨터에 Evoroute와 에이전트 로그인이 있어야 하고, 폴더는 그 컴퓨터의 경로로 적습니다. 바꾸는 동안 진행 중인 일은 있던 컴퓨터에서 계속되고, 되돌리면 다시 보입니다."
            >
              맡긴 일을 {machine.host}에서 실행
            </Check>
          </section>
          <Ports machine={machine} connected={view.state === "connected"} onSave={save} onOpen={(port) => run("machine_open_port", { port })} />
          <footer>
            <button className="quiet muted" onClick={() => run("machine_forget")}>연결 끊기</button>
            <p className="muted">그 컴퓨터의 터미널과 진행 중인 일은 계속됩니다.</p>
          </footer>
        </>
      )}
    </div>
  );
}

function Connect({ hosts, onConnect }: { hosts: string[]; onConnect(host: string): void }) {
  const [host, setHost] = useState("");
  const send = (event: FormEvent) => {
    event.preventDefault();
    onConnect(host.trim());
  };
  return (
    <form className="machine-form" onSubmit={send}>
      <input
        aria-label="컴퓨터 이름"
        placeholder="~/.ssh/config의 이름이나 사용자@주소"
        list="machine-hosts"
        spellCheck={false}
        value={host}
        onChange={(event) => setHost(event.target.value)}
      />
      <datalist id="machine-hosts">
        {hosts.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
      <button disabled={host.trim() === ""}>연결</button>
    </form>
  );
}

interface PortsProps {
  machine: Machine;
  connected: boolean;
  onSave(machine: Machine): Promise<boolean>;
  onOpen(port: number): void;
}

function Ports({ machine, connected, onSave, onOpen }: PortsProps) {
  const [text, setText] = useState("");
  const port = portOf(text);
  const add = async (event: FormEvent) => {
    event.preventDefault();
    if (port !== null && (await onSave({ ...machine, ports: [...new Set([...machine.ports, port])] }))) setText("");
  };
  return (
    <section>
      <h2>개발 서버 열기</h2>
      <p className="muted">
        {machine.host}에서 실행한 개발 서버를 이 Mac의 같은 주소(localhost)로 봅니다. 포트를 바꾸면 잠깐 끊겼다 다시 연결합니다.
      </p>
      {machine.ports.map((port) => (
        <div key={port} className="machine-head">
          <code>localhost:{port}</code>
          <button disabled={!connected} onClick={() => onOpen(port)}>
            브라우저에서 열기
          </button>
          <button className="quiet muted" onClick={() => void onSave({ ...machine, ports: machine.ports.filter((other) => other !== port) })}>빼기</button>
        </div>
      ))}
      <form className="machine-form" onSubmit={add}>
        <input aria-label="포트 번호" placeholder="포트 번호, 예: 3000" inputMode="numeric" value={text} onChange={(event) => setText(event.target.value)} />
        <button disabled={port === null}>더하기</button>
      </form>
    </section>
  );
}

export default definePane({ title: "다른 컴퓨터", component: MachinePane });
