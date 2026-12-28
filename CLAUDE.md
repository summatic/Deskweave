# Deskweave 작업 규칙

macOS용 데스크톱 작업 공간 앱입니다(Tauri 2, 화면은 React, 나머지는 Rust). 목표와 설치는 [README.md](README.md), 기능 설명은 [docs/guide.md](docs/guide.md), 창을 더하는 방법과 디자인 규칙은 [docs/development.md](docs/development.md), Mac에서 손으로 확인할 것은 [docs/mac-checks.md](docs/mac-checks.md), 화면과 동작의 결정은 [design/interaction-spec.md](design/interaction-spec.md)에 있습니다. 새 기능의 설명은 `docs/guide.md`에 씁니다.

## 일하는 원칙
Andrej Karpathy가 짚은 코딩 에이전트의 흔한 실수를 막는 네 가지입니다.

1. **먼저 생각합니다.** 무엇을 가정했는지 말합니다. 뜻이 여럿이면 조용히 고르지 않고 밝히고, 결과가 크게 달라지면 묻습니다. 더 쉬운 방법이 있으면 말합니다.
2. **단순하게 합니다.** 시킨 문제를 푸는 가장 적은 코드만 씁니다. 한 번 쓰는 코드를 추상화하거나, 나중을 위한 기능과 설정을 넣지 않습니다.
3. **필요한 곳만 고칩니다.** 상관없는 코드, 주석, 서식은 두고 주변 방식에 맞춥니다. 내 변경으로 쓸모없어진 것만 지우고, 원래 있던 문제는 알리기만 합니다.
4. **확인할 수 있는 목표로 끝냅니다.** 버그는 먼저 그것을 드러내는 테스트를 쓰고, 구조 변경은 앞뒤로 같은 테스트가 통과하는지 봅니다. 통과할 때까지 이어 갑니다.

## 명령
```sh
npm test                               # 화면 쪽 테스트
npm run design                         # 앱의 화면을 지어낸 답으로 브라우저에서 보기
npm run build                          # 타입 검사와 화면 빌드. Rust 빌드보다 먼저 한 번 필요
cd src-tauri
cargo fmt && cargo clippy --all-targets
cargo test                             # herdr, tmux, evoroute가 필요
cargo test --test desk                 # 테스트 파일 하나만
cd .. && npm run tauri dev             # 앱 실행
```

`tests/unchanged.rs`는 에이전트에게 가는 지시문과 워크플로우 정의를 저장해 둔 파일과 비교합니다. 일부러 바꿨을 때만 `UPDATE_UNCHANGED=1 cargo test --test unchanged`로 파일을 고치고, 차이를 확인합니다.

## 코드 구조 (`src-tauri/src`)
- `core/`: 규칙과 공통 타입. 화면, 프로세스, 파일, 네트워크, 시계, `core` 밖의 모듈을 쓰지 않습니다. 필요한 것은 `core/ports.rs`의 포트로 받거나 인자로 받습니다. `tests/boundaries.rs`가 검사합니다.
- `desk`: 대화와 작업의 흐름. 규칙은 `core`에 두고 여기서는 순서와 기록을 맡습니다.
- `agents/`: Claude Code와 Codex 실행. 답하는 에이전트는 항상 `agents/mod.rs`를 거쳐 `guard.rs`의 차단 안에서 실행합니다.
- 나머지 파일은 Evoroute, Herdr, Slack, 카카오톡, 기록 저장 같은 바깥 도구를 하나씩 맡습니다.

화면을 만들기 전에 [design/system.md](design/system.md)를 읽습니다. 색, 글자 크기, 간격, 모서리는 `src/themes.ts`와 `src/design/`에만 적고, 창의 CSS는 배치만 맡습니다. `test/design.test.ts`가 검사합니다.

개인 창과 회사 창은 계정과 폴더가 나뉩니다. 에이전트가 다른 창의 폴더에 닿을 수 있는 변경은 하지 않습니다.

화면과 오류의 글은 한국어로 쓰고, `npm run locale` 뒤에 `locale/`의 빈칸에 영어를 적습니다. 자세한 것은 [docs/development.md](docs/development.md)의 언어에 있습니다.

## 올리기
- git 워크트리는 저장소 안의 `.worktree/`에 만들고 거기서 작업합니다. 합친 뒤에는 워크트리와 브랜치를 지웁니다.
- 작업 브랜치에서 `develop`으로 PR을 올립니다. `main`은 저장소 주인이 요청할 때만 바꿉니다.
- macOS 검사가 통과한 뒤에 합칩니다.
- PR에는 실제 Mac에서 확인한 것과 Linux나 자동 검사로만 확인한 것을 나눠 적습니다. 확인하지 않은 것도 적습니다.

## 절대 커밋하지 않는 것
공개 저장소입니다. 토큰, 계정 정보, 회사 정보, second brain 내용, 개인 경로를 코드, 테스트, 커밋 메시지, PR에 넣지 않습니다. 시험에는 지어낸 값을 씁니다.
