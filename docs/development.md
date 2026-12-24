# 개발

**피드백 대기**에 다른 종류의 작업을 넣으려면 `src-tauri/src/attention.rs`의 `SOURCES`에 함수를 추가합니다. 목록에서 바로 답하게 하려면 `src/inbox/answers/<창 종류>.tsx`를 만듭니다.

창에 들어가는 화면 하나는 `src/panes/<종류>.tsx` 파일 하나입니다. `src/pane.ts`의 `definePane`으로 만들어 두면 앱이 알아서 찾습니다.

색은 `src/themes.ts`에만 적고, CSS에서는 `var(--bg)`, `var(--accent)` 같은 변수를 씁니다. `--accent`는 개인 창과 회사 창에서 서로 다른 색입니다. 테마를 추가하려면 `THEMES`에 항목을 넣습니다. 글자가 잘 읽히는 대비인지는 `npm test`가 확인합니다.

```sh
npm test
cd src-tauri && cargo test
cargo run --features tauri/custom-protocol --example artifact_isolation
npm run tauri dev
```

`artifact_isolation`은 `npm run build` 다음에 실행합니다. 악의적인 HTML을 실제 웹뷰에서 열어 앱의 명령이나 네트워크에 닿는지 확인합니다. `cargo test`에는 `herdr`, `tmux`, `evoroute`가 필요합니다. Linux에서는 macOS의 `sandbox-exec` 대신 `bwrap`으로 같은 시험을 합니다.
