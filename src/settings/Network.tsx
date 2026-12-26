import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { Problem } from "./fields.tsx";

/** Mirrors `Network` in src-tauri/src/network.rs. */
export interface Network {
  proxy: string;
  direct: string;
}

/** Mirrors `Reached` there. */
export interface Reached {
  name: string;
  problem: string | null;
}

export function NetworkSettings() {
  const [value, setValue] = useState<Network>();
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  useEffect(() => {
    invoke<Network>("network").then(setValue, (reason) => setError(String(reason)));
  }, []);
  const save = async (event: FormEvent) => {
    event.preventDefault();
    try {
      await invoke("save_network", { network: value });
      setValue(await invoke<Network>("network"));
      setError("");
      setStatus("저장했습니다. 이미 켜진 터미널과 Evoroute는 ‘관리’에서 끝냈다가 다시 열면 적용됩니다.");
    } catch (reason) {
      setStatus("");
      setError(String(reason));
    }
  };
  return (
    <section>
      <h3>네트워크 · 두 창에 함께 적용됩니다</h3>
      {value && (
        <form onSubmit={save}>
          <label className="settings-line">
            <span>
              프록시 주소
              <small>회사망에서 프록시를 거쳐야 할 때만 적습니다. 앱과 에이전트가 함께 씁니다.</small>
            </span>
            <input
              placeholder="http://주소:포트"
              spellCheck={false}
              value={value.proxy}
              onChange={(event) => setValue({ ...value, proxy: event.target.value })}
            />
          </label>
          <label className="settings-line">
            <span>
              프록시를 거치지 않을 주소
              <small>쉼표로 나눕니다. 이 Mac의 주소(localhost)는 적지 않아도 됩니다.</small>
            </span>
            <input
              placeholder="git.example.com, *.lab"
              spellCheck={false}
              value={value.direct}
              onChange={(event) => setValue({ ...value, direct: event.target.value })}
            />
          </label>
          <div className="settings-line">
            <span />
            <button>저장</button>
          </div>
        </form>
      )}
      <Problem>{error}</Problem>
      {status && <p role="status">{status}</p>}
      <Reach />
    </section>
  );
}

/** Tells a blocked service from a broken sign-in. */
function Reach() {
  const [found, setFound] = useState<Reached[]>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const check = async () => {
    setBusy(true);
    try {
      setFound(await invoke<Reached[]>("network_check"));
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
    setBusy(false);
  };
  return (
    <>
      <div className="settings-line">
        <span>
          연결 확인
          <small>이 네트워크에서 각 서비스에 닿는지 봅니다. 계정 정보는 보내지 않습니다.</small>
        </span>
        <button disabled={busy} onClick={check}>
          {busy ? "확인하는 중…" : "확인하기"}
        </button>
      </div>
      {found?.map(({ name, problem }) => (
        <div key={name} className="settings-line">
          <span>
            {name}
            {problem && <small>{problem}</small>}
          </span>
          <span className={problem ? "error" : "muted"}>{problem ? "닿지 않음" : "닿음"}</span>
        </div>
      ))}
      <Problem>{error}</Problem>
    </>
  );
}
