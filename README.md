# Deskweave

여러 AI 에이전트에게 한 앱에서 일을 시키고 결과를 받는 macOS 데스크톱 작업 공간입니다.

Claude Code, Codex, Antigravity 같은 코딩 에이전트부터 Slack의 봇과 Android 앱 속의 에이전트까지, 앱을 옮겨 다니지 않고 한곳에서 쓰는 것이 목표입니다. 할 일을 말하면 비서가 받아서 알맞은 에이전트와 모델에게 나눠 맡기고, 결정이 필요할 때만 묻습니다.

> 첫 버전을 만드는 중입니다. 아래에서 지금 되는 것과 아직 목표인 것을 나눠 적었습니다.

## 지금 되는 것

- **창으로 나뉘는 이중 프로필**: 창 두 개가 각자 다른 계정, 작업 폴더, second brain, 대화와 기록을 씁니다. 한 창의 에이전트는 다른 창의 폴더를 열지 못합니다.
- **한 앱에서 여러 모델**: Claude Code, Codex, Antigravity를 터미널에서 직접 쓰거나 일을 맡깁니다. 창마다 로그인한 계정과 남은 사용량이 보입니다.
- **말로 맡기기**: 비서에게 일을 시키면 리드가 계획을 세워 워크플로우를 만들고, 작업마다 난이도에 맞는 모델이나 직접 만든 봇을 골라 맡깁니다.
- **워크플로우**: 에이전트를 그래프로 이어 차례로, 또는 두 개까지 동시에 일하게 합니다. 워크플로우끼리 잇거나 정한 시각에 시작할 수도 있습니다.
- **서브에이전트에게 맡기기**: 작업 하나를 따로 띄운 에이전트에게 맡깁니다. 어떤 에이전트를 쓸지는 자동으로 고르거나 직접 정합니다. 코드는 복제본에서 고치므로 원본은 그대로입니다.
- **사용량에 따른 로드밸런싱**: 비서나 리드가 쓰는 모델의 사용량이 15% 아래로 남으면 Claude Code와 Codex가 서로 이어받습니다. 지금은 Codex를 쓸 수 있는 한쪽 창에서만 됩니다.
- **결과와 피드백**: 답이나 승인을 기다리는 일을 한곳에 모으고 Mac 알림으로 알려 줍니다. 결과와 바뀐 코드에 코멘트를 달아 다시 시키고, 버전을 비교합니다. 승인한 변경은 앱에서 커밋하고 PR로 올립니다.
- **카카오톡**(선택): Android 가상 기기(VM)의 카카오톡에서 고른 방을 읽고, 승인한 글만 보냅니다. 가상 기기는 직접 만들어 켜 두어야 합니다. 카카오가 제공하는 방식이 아니라서 계정 이용이 제한될 수 있습니다.

## 만들었지만 확인이 더 필요한 것

- **Slack으로 Pickle, Muse와 주고받기**(선택): 고른 채널에서 봇의 글을 읽고 봇에게 글을 보냅니다. 실제 Slack 워크스페이스에서는 아직 시험하지 않았습니다.
- **다른 컴퓨터를 SSH로 쓰기**(선택): 다른 Mac이나 Linux 컴퓨터의 터미널을 앱에서 열고, 맡긴 일을 거기서 실행하고, 개발 서버를 이 Mac에서 봅니다. 실제 두 컴퓨터로는 아직 시험하지 않았습니다.

## 앞으로의 목표

- **앱 안의 Android VM**: 별도 에뮬레이터 창 없이 Deskweave가 VM을 켜고 끄고, 화면을 작업면의 탭으로 보여 줍니다.
- **VM으로 연결하는 에이전트**: Pickle과 Muse의 Android 앱에 직접 일을 시키고 결과를 받아 옵니다.
- **더 많은 에이전트**: 닷츠(Dots)를 비롯한 다른 에이전트도 같은 방식으로 일을 맡기고 결과를 받습니다.
- **모든 에이전트를 아우르는 라우팅**: 일의 종류와 남은 사용량을 보고, 연결된 모든 에이전트 중에서 맡길 곳과 워크플로우를 알아서 정합니다.

## 어떻게 움직이나

```mermaid
flowchart LR
  me[나] <--> secretary[비서]
  secretary --> lead[리드]
  lead --> workflow[워크플로우]
  workflow --> agents[Claude Code · Codex · Antigravity]
  agents --> review[결과와 피드백]
  review --> me
  secretary <-. 선택 .-> channels[Slack의 봇 · VM의 카카오톡]
```

터미널은 [Herdr](https://github.com/herdrdev/herdr)가, 맡긴 작업과 워크플로우는 [Evoroute](https://github.com/summatic/Evoroute)가 실행합니다. 둘 다 앱과 따로 돌기 때문에 앱을 꺼도 하던 작업은 계속됩니다.

## 설치

Apple Silicon Mac, Node.js 22.18 이상, [Rust](https://rustup.rs), Xcode Command Line Tools가 필요합니다. 쓸 에이전트의 CLI(`claude`, `codex`, `agy`)도 설치해 두세요.

```sh
brew install herdr tmux
git clone https://github.com/summatic/Evoroute.git
(cd Evoroute && npm ci && npm run build && npm link)
git clone -b develop https://github.com/summatic/deskweave.git
cd deskweave
npm install
npm run tauri build
open src-tauri/target/release/bundle/macos/Deskweave.app
```

처음 켜면 창마다 환경설정(⌘,)에서 계정을 연결합니다. 기존 `~/.claude`와 `~/.codex` 로그인은 쓰거나 바꾸지 않습니다. 에이전트가 고칠 프로젝트는 그 창의 폴더(`~/Deskweave` 아래) 안에 두어야 합니다.

Slack과 카카오톡은 따로 준비해야 합니다: [Slack 연결](docs/guide.md#slack-연결-선택), [카카오톡 연결](docs/guide.md#카카오톡-연결-선택).

## 알아 둘 점

- 폴더 차단은 실수를 막는 장치입니다. 두 창은 같은 macOS 사용자로 실행되므로, 일부러 우회하려는 프로그램까지 막지는 못합니다.
- Codex와 Antigravity에게는 지금 두 창 중 한쪽에서만 일을 맡길 수 있습니다. 어느 창인지와 그 이유는 [에이전트에게 일 맡기기](docs/guide.md#에이전트에게-일-맡기기)에 있습니다.

## 문서

- [사용법](docs/guide.md): 화면, 비서, 봇, 워크플로우, 외부 연결, 앱 정리, 알려진 한계
- [Mac에서 확인할 것](docs/mac-checks.md): 설치한 뒤 직접 해 보는 점검
- [개발](docs/development.md): 화면과 테마 추가, 테스트

## 라이선스

[MIT](LICENSE). 함께 들어 있는 글꼴 [Pretendard](https://github.com/orioncactus/pretendard)는 [SIL Open Font License 1.1](src/design/fonts/LICENSE.txt)입니다.
