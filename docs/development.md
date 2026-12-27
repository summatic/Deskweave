# 개발

**피드백 대기**에 다른 종류의 작업을 넣으려면 `src-tauri/src/attention.rs`의 `SOURCES`에 함수를 추가합니다. 목록에서 바로 답하게 하려면 `src/inbox/answers/<창 종류>.tsx`를 만듭니다.

창에 들어가는 화면 하나는 `src/panes/<종류>.tsx` 파일 하나입니다. `src/pane.ts`의 `definePane`으로 만들어 두면 앱이 알아서 찾습니다.

## 디자인

무엇을 언제 쓰는지는 [디자인 시스템](../design/system.md)에 있습니다. 여기서는 고치는 방법만 적습니다.

`npm run design`은 앱의 실제 화면을 브라우저에서 엽니다. Rust 빌드도 Mac도 필요 없고, CSS를 저장하면 바로 바뀝니다. 위에서 화면, 테마, 모양, 창을 고르고, **모든 테마**로 열 가지를 나란히 봅니다. `npm run tauri dev`가 켜져 있으면 대신 브라우저에서 `http://localhost:1420/design/preview/`를 엽니다. 답은 `design/preview/answers.ts`에 지어낸 값이라 저장하거나 보내는 동작은 되지 않습니다. 비치는 배경화면은 흉내 낸 그림입니다. 터미널과 macOS 웹뷰에서만 다른 모양은 앱에서 확인합니다.

| 바꾸거나 더할 것 | 자리 |
|---|---|
| 색, 테마 | `src/themes.ts`의 `THEMES`. 글자가 잘 읽히는 대비인지 `npm test`가 확인합니다 |
| 모양(유리, 빛, 전부 투명, 기본) | 목록은 `src/looks.ts`, 바탕과 빛은 `src/design/tokens.css`의 `data-look`, 조각의 자리는 `src/design/looks.css` |
| 글자 크기, 간격, 버튼 높이, 모서리, 겹치는 순서, 그림자 | `src/design/tokens.css` |
| 버튼, 입력칸, 목록의 줄, 카드, 코드, 메뉴, 대화상자, 흐린 글과 오류 글 | `src/design/parts.css` |
| 아이콘 | `src/icons.tsx` |
| 창 하나의 배치 | 그 창의 CSS |
| 미리보기에 화면 더하기 | `design/preview/screens.ts`, 답은 `answers.ts` |

- 창의 CSS에는 색, 글자 크기, 간격, 모서리를 값으로 적지 않고 `var(--bg)`, `var(--font-small)`, `var(--space-8)`, `var(--radius-card)` 같은 변수를 씁니다. 값을 적거나 없는 변수를 쓰면 `test/design.test.ts`가 파일과 줄을 알려 줍니다.
- 부품이나 값을 더하면 `design/system.md`에도 쓰임을 적습니다. `node design/publish.ts <폴더>`는 이 코드와 문서에서 디자인 시스템 페이지의 파일을 만듭니다. 코드가 정본이고 페이지는 따라옵니다.

## 언어

코드에는 한국어만 씁니다. 따로 표시하지 않아도 빌드할 때 한국어 글자마다 `locale/`에 있는 영어가 붙습니다.

- 글을 더하거나 바꾼 뒤 `npm run locale`을 실행하면 영어가 필요한 글이 빈칸으로 더해지고, 쓰지 않는 글은 빠집니다. 빈칸이 남으면 `npm test`가 파일과 줄을 알려 줍니다.
- `locale/en.json`은 화면(`src`), `locale/core.en.json`은 Rust 쪽 글입니다. 사용자가 볼 일이 없는 Rust 글은 `null`로 둡니다. 여러 줄인 글은 에이전트에게 가는 지시문으로 보고 찾지 않습니다.
- `{0}`은 값이 들어갈 자리이고, `{0|file|files}`는 그 값이 1인지에 따라 고르는 말입니다. 같은 말이 파일마다 뜻이 다르면 `"실행 @src/workflows/RunView.tsx"`처럼 그 파일의 영어를 따로 적습니다.
- 화면의 글을 비교하거나 저장 이름으로 쓰지 않습니다. 언어가 바뀌면 달라집니다. 날짜의 언어는 `"ko-KR"`로 적으면 함께 바뀝니다.
- Rust의 오류와 `problem`, `reason`, `error`, `detail`, `warnings`에 담은 글은 화면에 닿을 때 영어가 됩니다. Mac 알림이나 제목처럼 다른 곳에 쓰는 글은 `language::say`로 만듭니다.
- `npm run design`에서 언어를 골라 봅니다.

## 검사

```sh
npm test
cd src-tauri && cargo test
cargo run --features tauri/custom-protocol --example artifact_isolation
npm run tauri dev
```

`artifact_isolation`은 `npm run build` 다음에 실행합니다. 악의적인 HTML을 실제 웹뷰에서 열어 앱의 명령이나 네트워크에 닿는지 확인합니다. `cargo test`에는 `herdr`, `tmux`, `evoroute`, `lightpanda`, Google Chrome이 필요합니다. Linux에서는 macOS의 `sandbox-exec` 대신 `bwrap`으로 같은 시험을 합니다.
