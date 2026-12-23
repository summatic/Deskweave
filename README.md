# Deskweave

개인용 창과 회사용 창을 나눠 쓰는 macOS 데스크톱 작업 공간입니다. 지금은 첫 버전을 만드는 중입니다.

## 무엇이 들어 있나

- 창 두 개(개인, 회사). 창마다 왼쪽에 프로필이 있고, 프로필을 바꾸면 창 전체의 배치가 바뀝니다(⌘1~⌘9).
- 나누고, 탭으로 묶고, 끌어서 오른쪽 패널로 옮길 수 있는 터미널 여러 개. 배치는 각 창 폴더의 `layout.json`에 저장되어 앱을 다시 켜면 돌아옵니다. 터미널은 [Herdr](https://github.com/herdrdev/herdr)가 실행하므로 앱을 꺼도 계속됩니다.
- WebKit에서 한글이 자모로 깨지는 [xterm.js 문제](https://github.com/xtermjs/xterm.js/issues/6284)의 보정.
- 테마 10개와 시스템 설정 따라가기. 오른쪽 위 설정에서 고르면 두 창과 터미널 색이 함께 바뀝니다.
- 창마다 다른 Claude Code·Codex 계정과 second brain 폴더.
- 에이전트에게 일을 맡기고 진행 상황과 결과를 보는 **에이전트 작업** 창. 창마다 따로 실행되는 [Evoroute](https://github.com/summatic/Evoroute)가 일을 맡으므로 앱을 꺼도 계속됩니다.
- 정한 시각에 워크플로우를 시작하는 **예약 실행** 창. 매일, 평일, 고른 요일, 한 번 중에서 고릅니다.
- 에이전트를 그래프로 이어 순서대로 일하게 하는 **워크플로우** 창. 노드마다 할 일과 모델을 정하고 결과를 따로 봅니다.
- 창 아래 상태표시줄에 그 창에서 로그인한 계정, 요금제, 5시간·주간 사용량. 누르면 초기화 시각과 모델별 사용량이 나옵니다. 화면에 보이는 동안 5분마다 새로 읽습니다.
- 자기 창의 second brain을 원문과 렌더링한 모습으로 보는 창, 에이전트가 만든 HTML과 Markdown을 보는 Artifacts 창.
- 한 창에서 실행한 프로그램이 다른 창의 폴더를 열지 못하게 하는 차단(macOS `sandbox-exec`). 홈 폴더에서는 자기 창의 폴더와 캐시 같은 일부 폴더만 바꿀 수 있습니다.

각 창의 파일은 `~/Deskweave/personal`과 `~/Deskweave/work`에 있습니다. 기존 `~/.claude`와 `~/.codex` 로그인은 쓰거나 바꾸지 않습니다. 작업할 프로젝트도 각 창의 폴더 안에 두어야 수정할 수 있습니다.

## 준비

Apple Silicon Mac, Node.js 22.18 이상, [Rust](https://rustup.rs), Xcode Command Line Tools가 필요합니다.

```sh
brew install herdr tmux
git clone https://github.com/summatic/Evoroute.git
(cd Evoroute && npm ci && npm run build && npm link)
npm install
npm run tauri build
open src-tauri/target/release/bundle/macos/Deskweave.app
```

## 문서 창

| 창 | 보여 주는 폴더 | 파일 |
|---|---|---|
| Second brain | `~/Deskweave/<personal 또는 work>/second-brain` | Markdown |
| Artifacts | `~/Deskweave/<personal 또는 work>/artifacts` | HTML, Markdown |

폴더가 바뀌면 몇 초 안에 화면도 바뀝니다. 이름이 `.`으로 시작하는 파일과 폴더, `node_modules`, 심볼릭 링크는 보여 주지 않습니다. 다른 창의 폴더를 가리키는 링크로 차단을 우회하지 못하게 하기 위해서입니다.

앱은 Claude Code와 Codex가 결과물을 Artifacts 폴더에 저장하도록 창마다 안내 파일(`accounts/claude/CLAUDE.md`, `accounts/codex/AGENTS.md`)을 만듭니다. 이미 있는 파일은 바꾸지 않습니다. 이 버전을 쓰기 전부터 켜져 있던 터미널에는 새 폴더 주소가 없으므로 [정리](#정리)의 명령으로 끝내고 다시 여세요.

에이전트가 만든 HTML은 스크립트를 실행할 수 있지만, 앱의 명령, second brain, 인터넷에는 접근하지 못합니다. 그래서 CDN이나 웹 글꼴을 쓰는 HTML은 제대로 보이지 않습니다.

### second brain을 GitHub와 동기화하기 (선택)

기본은 꺼져 있고 창마다 따로 켭니다.

1. GitHub에서 비공개 저장소를 만듭니다. 공개 저장소는 연결하지 않습니다.
2. [fine-grained 토큰](https://github.com/settings/personal-access-tokens/new)을 만듭니다. 그 저장소 하나만 고르고 **Contents**를 **Read and write**로 둡니다.
3. Second brain 창의 **GitHub 동기화**에 저장소와 토큰을 넣습니다. 토큰은 macOS 키체인에 저장됩니다.

**지금 동기화**를 누를 때만 동기화합니다. 폴더의 숨김 파일도 올라가므로 제외할 것은 `.gitignore`에 적으세요. 같은 문서가 양쪽에서 바뀌어 합칠 수 없으면 저장소의 내용이 남고, 이 Mac에서 쓴 내용은 저장소의 이전 커밋에 남습니다. 그런 문서는 동기화가 끝난 뒤 이름을 보여 줍니다.

## Mac에서 확인할 것

### 1. 한글 입력

1. 터미널에 `안녕하세요 값이 했다 읽었습니다`를 입력합니다.
2. 글자 중간에 Backspace를 누르고, 빠르게도 입력해 봅니다.
3. `claude`나 `codex` 입력창에서도 같은 문장을 입력합니다.

깨지면 오른쪽 위 설정에서 **입력 기록**을 켜고 다시 입력한 뒤 **기록 복사**로 내용을 남겨 주세요. 입력한 글자가 그대로 담기므로 비밀번호를 입력할 때는 꺼 두세요. **한글 보정**을 끄면 보정 전 동작과 비교할 수 있습니다.

### 2. 스크롤과 복사

1. `seq 1 500`을 실행하고 트랙패드로 위아래로 움직입니다.
2. 글자를 끌어 선택하고 Cmd+C, Cmd+V를 합니다.
3. 화면보다 긴 줄이나 지나간 출력은 터미널 오른쪽 위에 마우스를 올리면 나오는 **최근 출력 복사**를 씁니다. 끌어서 복사하면 자동으로 줄이 바뀐 곳에 줄바꿈이 들어갑니다.

### 3. 프로필과 배치

1. 터미널 탭 줄 오른쪽의 단추로 터미널을 나누고, 탭을 끌어 다른 자리와 오른쪽 패널로 옮깁니다.
2. 프로필을 추가하고 오가면서 터미널에서 실행 중인 작업이 이어지는지 봅니다.
3. 앱을 껐다 켜서 배치가 돌아오는지 봅니다.

실행 중인 프로그램이 있는 터미널은 탭을 닫아도 끝나지 않습니다. **창 추가**에서 다시 열거나 끝냅니다.

### 4. 계정 분리

1. 개인 창에서 `claude`와 `codex login`으로 개인 계정에 로그인합니다.
2. 회사 창에서 회사 계정으로 똑같이 합니다.
3. 두 창의 아래 상태표시줄에 서로 다른 계정이 보이는지 봅니다. 로그인 직후에는 오른쪽 아래 시각을 눌러 다시 확인합니다.
   사용량은 `claude`의 `/usage`, `codex`의 `/status`와 비교합니다.
4. 두 창에서 동시에 질문을 하나씩 해 봅니다.

### 5. 폴더 차단

두 창의 터미널에서 각각 실행합니다. 두 번째 명령은 로그인한 에이전트에게 실제로 읽어 보라고 시키므로 사용량이 조금 듭니다.

```sh
<저장소 폴더>/scripts/check-agents.sh
<저장소 폴더>/scripts/check-agents.sh --with-login
```

모두 `차단됨`이나 `동작함`이어야 합니다.

### 6. 메모리

앱을 켠 채로 다른 터미널 앱에서, 상황마다 한 번씩 실행합니다. 결과는 `memory-results.jsonl`에 쌓입니다.

```sh
scripts/measure-memory.py "앱만 켬"
scripts/measure-memory.py "두 창에서 Claude Code와 Codex 실행"
scripts/measure-memory.py "위 상태에 Android VM 추가"
```

### 7. GitHub

1. 개인 창의 GitHub 패널에서 **토큰 만들기**를 눌러 개인 계정의 토큰을 만들고 붙여 넣습니다.
2. 회사 창에서 회사 계정으로 똑같이 합니다. 회사가 토큰 승인을 요구하면 승인되기 전까지 비공개 저장소는 보이지 않습니다.
3. 두 창에 서로 다른 계정의 PR과 이슈가 보이는지 봅니다.

토큰은 창마다 따로 macOS 키체인에 저장합니다. 앱을 다시 빌드하면 macOS가 키체인 접근을 한 번 더 물을 수 있습니다.

## 에이전트에게 일 맡기기

**창 추가**에서 **에이전트 작업**을 엽니다. 처음 열 때 그 창의 Evoroute(0.4.0 이상)가 폴더 차단 안에서 시작됩니다.

| 작업 방식 | 하는 일 | 자동 선택 순서 |
| --- | --- | --- |
| 읽고 답하기 | 폴더를 읽고 답합니다. 폴더를 바꾸지 말라는 모드로 실행합니다 | 개인: Claude Code, Antigravity / 회사: Claude Code |
| 복제본에서 수정 | 저장소의 마지막 커밋을 복제해 고치고 브랜치에 커밋합니다. 원래 저장소는 그대로이며, 결과 화면의 명령으로 변경을 가져옵니다 | 개인: Claude Code, Codex, Antigravity / 회사: Claude Code |

- 창마다 한 번에 하나씩 실행하고 나머지는 대기합니다. 두 창을 합쳐 최대 두 개입니다.
- 한 시간에 6개까지 맡길 수 있습니다. `~/Deskweave/<창>/evoroute/config.json`의 `limits`로 바꿉니다([설명](https://github.com/summatic/Evoroute#운영-설정-파일-evoroute_homeconfigjson)).
- 창 안의 터미널에서 `evoroute list`를 실행하면 그 창의 작업이 보입니다.
- Codex는 자체 샌드박스를 끄고 실행하므로 읽기 전용을 보장하지 못합니다. 그래서 수정 작업에만 쓰고, 개인 창에서만 고를 수 있습니다.
- Antigravity는 Mac에 로그인이 하나뿐이라 회사 창에서도 개인 계정으로 실행됩니다. 그래서 개인 창에서만 고를 수 있습니다. 맡긴 작업에서는 셸 명령을 거부하고 실패로 끝나므로 개인 창에서도 마지막 순서입니다.

### 정한 시각에 실행하기

**창 추가**에서 **예약 실행**을 엽니다. 예약은 그 창의 Evoroute가 보관하고 실행합니다.

- 앱을 닫아도 실행됩니다. Mac을 다시 켰을 때는 앱을 한 번 열어야 하며, 예약이 남아 있으면 앱이 Evoroute를 바로 시작합니다.
- Mac이 꺼져 있거나 잠자는 동안 지난 예약은 Mac을 깨우거나 앱을 열었을 때 한 번만 실행합니다.
- 시간당 작업 수 한도에 걸리는 등 시작하지 못한 예약은 이유를 보여 주고, 그 회차를 다시 시도하지 않습니다.
- 다른 컴퓨터의 Evoroute를 쓰면 반복 예약의 시각은 그 컴퓨터의 시간대를 따릅니다.

### 다른 컴퓨터의 Evoroute 쓰기

SSH로 포트를 연결하고(양쪽 포트 번호가 같아야 합니다) `~/Deskweave/engines.json`에 주소와 토큰 파일을 적습니다. 이때 앱은 Evoroute를 직접 시작하지 않습니다. 그 컴퓨터에 `src-tauri/workflows`의 두 파일을 `evoroute workflow add`로 등록해 두고, 폴더는 그 컴퓨터의 경로로 적습니다.

```json
{ "work": { "address": "http://127.0.0.1:7912", "token_file": "/절대/경로/token" } }
```

## 워크플로우 만들기

**창 추가**에서 **워크플로우**를 엽니다. **새로 만들기**에서 빈 것이나 템플릿(리드와 작업자, 만들고 검토, 나눠서 조사)을 고릅니다.

1. 노드를 추가하고, 아래쪽 점을 끌어 다음 노드에 잇습니다. 앞 노드의 결과가 다음 노드에 전달됩니다.
2. 노드마다 할 일, 읽기만 할지 고칠지, 끝난 뒤 실행할 확인 명령을 적습니다.
3. 모델은 난이도(상, 중, 하)로 고르거나 노드에 직접 정합니다. 난이도마다 쓸 에이전트, 모델, 강도는 **난이도별 모델**에서 정합니다.
4. **실행**에서 전체 요청과 폴더를 넣고 시작합니다. 노드를 누르면 그 노드의 진행 기록과 결과가 보입니다.

- 노드는 한 번에 하나씩, 이어진 순서대로 실행합니다. 갈라진 노드도 아직 동시에 실행하지 않습니다.
- 에이전트가 질문하면 **내 답 기다림**으로 멈추고, 답하면 이어서 합니다.
- 시작하지 못하거나 실패한 노드는 이유를 보여 주고 멈춥니다. 저절로 다시 하지 않습니다. 확인 명령이 실패했을 때만 고칠 기회를 두 번 더 줍니다.
- 고치는 노드는 저장소의 복제본에서 일하고 원래 저장소는 바꾸지 않습니다. 고치는 노드 다음의 읽는 노드는 그 복제본을 봅니다.
- 고를 수 있는 에이전트는 위의 표와 같습니다. 회사 창은 Claude Code만 씁니다.
- 저장한 워크플로우는 `~/Deskweave/workflows/<창>`에 있습니다. 에이전트가 바꾸지 못하는 곳입니다.

## Slack 연결 (선택)

Muse, Pickle 같은 외부 봇이 올린 글을 보는 창입니다. 직접 고른 채널을 읽기만 하며, 켜지 않으면 Slack에 접속하지 않습니다. 개인 창과 회사 창은 따로 연결합니다.

1. Slack 창에서 **Slack 앱 만들기**를 누르고 워크스페이스를 고릅니다. 필요한 권한은 [미리 채워져 있습니다](src/slack/manifest.json).
2. Slack의 **Install App**에서 설치합니다. 워크스페이스에 따라 관리자 승인이 필요합니다.
3. **OAuth & Permissions**의 Bot User OAuth Token(`xoxb-`)을 Slack 창에 붙여 넣습니다. 토큰은 macOS 키체인에 저장됩니다.
4. 볼 채널에서 `/invite @Deskweave`를 입력하고, Slack 창의 **채널 관리**에서 고릅니다.

- 글쓰기처럼 읽기에 필요 없는 권한이 있는 토큰은 연결하지 않습니다.
- 앱을 다른 워크스페이스에 배포(Manage Distribution)하지 마세요. Slack이 읽기를 1분에 한 번, 15개로 제한할 수 있습니다.
- 보고 있는 채널만 10초마다 새로 읽습니다. 다른 탭에 가려지면 멈춥니다.

## 정리

터미널은 앱을 꺼도 남습니다. 끝내려면 다음을 실행합니다.

```sh
herdr session stop deskweave-personal
herdr session stop deskweave-work
```

맡긴 작업도 앱을 꺼도 계속됩니다. Evoroute를 끝내려면 그 창의 터미널에서 `evoroute cancel <작업 ID>`로 남은 작업을 취소한 뒤 다음을 실행합니다.

```sh
kill "$(lsof -tiTCP:$EVOROUTE_PORT -sTCP:LISTEN)"
```

## 알려진 한계

- 차단은 실수를 막는 장치입니다. 두 창은 같은 macOS 사용자로 실행되므로, 일부러 우회하려는 프로그램까지 막지는 못합니다.
- 읽기를 막는 대상은 다른 창의 `~/Deskweave` 폴더뿐입니다. 홈 폴더의 나머지는 두 창에서 모두 읽을 수 있습니다.
- macOS는 샌드박스 안에서 샌드박스를 또 켜지 못합니다. 그래서 이 앱 안에서는 Codex 자체 샌드박스를 끄고 창 전체의 차단에 맡깁니다. Codex 샌드박스가 기본으로 막던 네트워크 접속은 막지 않습니다. Claude Code의 `/sandbox`와 Antigravity의 `--sandbox`, `--mode auto`도 켜지 마세요.
- 같은 이유로 앱 터미널(zsh)에서 입력한 `agy`는 자체 샌드박스와 `auto` 모드를 끄고 시작합니다. 명령과 수정은 Antigravity가 먼저 물어봅니다. 다른 셸이나 스크립트에서 실행한 `agy`에는 적용되지 않아 셸 명령이 실패할 수 있습니다.
- Antigravity에는 Artifacts 폴더를 자동으로 안내하지 않습니다. 설정이 두 창에 공통이기 때문입니다. `$DESKWEAVE_ARTIFACTS`에 저장하라고 직접 말해 주세요.
- Antigravity는 로그인과 설정을 Mac 한 대에 하나만 저장하므로 두 창이 같은 계정을 씁니다. 회사 자료가 개인 계정으로 가지 않도록 회사 창에서는 `agy`를 실행할 수 없게 막아 두었습니다. 스크립트나 다른 에이전트가 실행해도 막힙니다.
- 사용량은 Claude Code와 Codex에 직접 물어봅니다. Claude Code의 사용량 응답은 아직 실험적 기능이라, 업데이트로 바뀌면 `사용량 모름`으로 나올 수 있습니다. Antigravity의 계정과 사용량은 보여 주지 않습니다.
- 세분화된 GitHub 토큰 하나로는 계정 하나나 조직 하나의 비공개 저장소만 볼 수 있습니다. 창마다 토큰을 하나만 저장합니다.
- 터미널 안의 프로그램에 마우스 클릭은 전달하지 않습니다.

## 개발

창에 들어가는 화면 하나는 `src/panes/<종류>.tsx` 파일 하나입니다. `src/pane.ts`의 `definePane`으로 만들어 두면 앱이 알아서 찾습니다.

색은 `src/themes.ts`에만 적고, CSS에서는 `var(--bg)`, `var(--accent)` 같은 변수를 씁니다. `--accent`는 개인 창과 회사 창에서 서로 다른 색입니다. 테마를 추가하려면 `THEMES`에 항목을 넣습니다. 글자가 잘 읽히는 대비인지는 `npm test`가 확인합니다.

```sh
npm test
cd src-tauri && cargo test
cargo run --features tauri/custom-protocol --example artifact_isolation
npm run tauri dev
```

`artifact_isolation`은 `npm run build` 다음에 실행합니다. 악의적인 HTML을 실제 웹뷰에서 열어 앱의 명령이나 네트워크에 닿는지 확인합니다. `cargo test`에는 `herdr`, `tmux`, `evoroute`가 필요합니다. Linux에서는 macOS의 `sandbox-exec` 대신 `bwrap`으로 같은 시험을 합니다.
