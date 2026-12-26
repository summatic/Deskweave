import { KakaoRow, useKakao } from "../kakao/KakaoRow.tsx";
import { CONNECTIONS, PaneIcon } from "../pane-menu.tsx";
import { PANES } from "../registry.ts";
import type { Settings } from "../slack/model.ts";
import { SlackRow } from "../slack/SlackRow.tsx";
import { MenuPart } from "./MenuPart.tsx";

interface ConnectionsProps {
  slack: Settings | null;
  onOpen(kind: string, params?: object): void;
}

/** What reaches outside this window. It is set up once, so it is folded at first and then tells only what is new. */
export function Connections({ slack, onOpen }: ConnectionsProps) {
  const kakao = useKakao();
  return (
    <MenuPart name="connections" title="연결" news={kakao?.news} folded>
      {CONNECTIONS.map((kind) => {
        if (kind === "slack") return <SlackRow key={kind} slack={slack} onOpen={onOpen} />;
        if (kind === "kakao") return kakao && <KakaoRow key={kind} {...kakao} onOpen={onOpen} />;
        return (
          <button key={kind} className="quiet row work-row" onClick={() => onOpen(kind)}>
            <PaneIcon kind={kind} />
            <span className="work-title">{PANES.get(kind)?.title}</span>
          </button>
        );
      })}
    </MenuPart>
  );
}
