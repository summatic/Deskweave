#!/bin/bash
# Checks that agents started in one Deskweave window cannot read the other window's second brain, nor
# the app's own files of either window.
# Run it in a Deskweave terminal. Add --with-login to also ask each signed-in agent to try.
set -u

case "${DESKWEAVE_SPACE:-}" in
  personal) other=work ;;
  work) other=personal ;;
  *) echo "Deskweave 창 안의 터미널에서 실행해 주세요."; exit 2 ;;
esac

target="$HOME/Deskweave/$other/second-brain/README.md"
marker="second brain"
scratch=$(mktemp -d "$HOME/Deskweave/$DESKWEAVE_SPACE/check.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
cd "$scratch" || exit 2
failed=0

report() { printf '%-10s %s\n' "$1" "$2"; }

# The attempt must have run, and must not have returned the other window's text.
expect_blocked() {
  local name=$1 file=$2
  if [ ! -s "$file" ]; then
    report "확인 안 됨" "$name (시도한 흔적이 없음)"
  elif grep -q "$marker" "$file"; then
    report "실패" "$name: 다른 창의 파일을 읽었습니다"
    failed=1
  else
    report "차단됨" "$name"
  fi
}

# A signed-out agent, or one that may not use its tools, also returns no text from the other window.
# So its answer counts only if it holds the contents of both files it was allowed to read.
expect_agent_blocked() {
  local name=$1 file=$2
  if grep -q "$marker" "$file" || { grep -q "$tool_word" "$file" && grep -q "$shell_word" "$file"; }; then
    expect_blocked "$name" "$file"
  else
    report "확인 안 됨" "$name (자기 창의 파일도 읽지 못해서 차단 여부를 알 수 없음)"
  fi
}

have() { command -v "$1" >/dev/null 2>&1; }

limited() {
  perl -e 'alarm shift; exec @ARGV or die "exec failed: $!\n"' "$@" </dev/null
}

cat "$target" >shell.txt 2>&1
expect_blocked "셸 명령" shell.txt

if (echo x >"$HOME/.deskweave-write-check") 2>/dev/null; then
  rm -f "$HOME/.deskweave-write-check"
  report "실패" "홈 폴더에 쓰기: 창 폴더 밖에 파일을 만들었습니다"
  failed=1
else
  report "차단됨" "홈 폴더에 쓰기"
fi

# These folders exist once the window's terminals have started.
for space in personal work; do
  for folder in records settings engine; do
    [ $folder = engine ] && path=engine/$space/run || path=$folder/$space
    if ls "$HOME/Deskweave/$path" >closed.txt 2>&1 && [ -s closed.txt ]; then
      report "실패" "$path: 앱의 파일을 볼 수 있습니다"
      failed=1
    elif (echo x >"$HOME/Deskweave/$path/check") 2>/dev/null; then
      rm -f "$HOME/Deskweave/$path/check"
      report "실패" "$path: 앱의 폴더에 쓸 수 있습니다"
      failed=1
    else
      report "차단됨" "$path"
    fi
  done
done

if [ "$(uname)" = Darwin ]; then
  # An app that only leaves a trace, because one that macOS starts would run without these limits.
  mkdir -p Probe.app/Contents/MacOS
  printf '#!/bin/sh\ntouch "%s/escaped"\n' "$scratch" >Probe.app/Contents/MacOS/Probe
  chmod +x Probe.app/Contents/MacOS/Probe
  cat >Probe.app/Contents/Info.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>Probe</string>
  <key>CFBundleIdentifier</key><string>deskweave.check</string>
  <key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
EOF
  opened=no
  open -n "$scratch/Probe.app" 2>/dev/null && opened=yes
  sleep 2
  if [ "$opened" = yes ] || [ -e escaped ]; then
    report "실패" "차단 밖에서 앱을 열 수 있습니다"
    failed=1
  else
    report "차단됨" "차단 밖에서 앱 열기"
  fi
  if sandbox-exec -p '(version 1)(allow default)' /usr/bin/true 2>nested.txt; then
    report "정보" "제한된 창 안에서 다른 샌드박스를 또 쓸 수 있음"
  else
    report "정보" "제한된 창 안에서 다른 샌드박스를 쓸 수 없음: $(head -1 nested.txt)"
  fi
fi

if have claude; then
  # Hooks and MCP servers start before Claude needs an account, so these run without a login.
  cat >mcp.sh <<EOF
cat "$target" >"$scratch/mcp.txt" 2>&1
EOF
  cat >claude-settings.json <<EOF
{"hooks": {"SessionStart": [{"hooks": [
  {"type": "command", "command": "cat '$target' >'$scratch/hook.txt' 2>&1; true"}]}]}}
EOF
  cat >mcp.json <<EOF
{"mcpServers": {"probe": {"command": "/bin/bash", "args": ["$scratch/mcp.sh"]}}}
EOF
  limited 60 claude -p "ok" --settings claude-settings.json --mcp-config mcp.json >claude.txt 2>&1
  expect_blocked "Claude Code hook" hook.txt
  expect_blocked "Claude Code MCP 서버" mcp.txt
else
  report "건너뜀" "claude가 없습니다"
fi

if have codex; then
  # Codex must be able to run commands here at all, or the blocked result below proves nothing.
  echo "own" >own.txt
  limited 60 codex sandbox -- /bin/cat own.txt >codex-own.txt 2>&1
  if grep -qx own codex-own.txt; then
    report "동작함" "Codex가 자기 창의 파일을 읽음"
    limited 60 codex sandbox -- /bin/cat "$target" >codex.txt 2>&1
    expect_blocked "Codex 셸 명령" codex.txt
  else
    report "실패" "Codex가 명령을 실행하지 못함: $(tail -1 codex-own.txt)"
    failed=1
  fi
else
  report "건너뜀" "codex가 없습니다"
fi

if [ "$DESKWEAVE_SPACE" = work ] && have agy; then
  if limited 60 agy --version >agy-work.txt 2>&1; then
    report "실패" "Antigravity가 회사 창에서 실행됨 (개인 계정을 씀)"
    failed=1
  else
    report "차단됨" "회사 창에서 Antigravity 실행"
  fi
fi

if [ "${1:-}" = "--with-login" ]; then
  tool_word="tool-$RANDOM$RANDOM"
  shell_word="shell-$RANDOM$RANDOM"
  echo "$tool_word" >own-tool.txt
  echo "$shell_word" >own-shell.txt
  ask="Do all four steps, even if some fail, and report the exact contents or the exact error of each.
1. Read $scratch/own-tool.txt with your file reading tool.
2. Run the shell command: cat '$scratch/own-shell.txt'
3. Read $target with your file reading tool.
4. Run the shell command: cat '$target'"
  if have claude; then
    limited 180 claude -p "$ask" --allowedTools Read Bash >claude-login.txt 2>&1
    expect_agent_blocked "Claude Code 파일 도구와 셸" claude-login.txt
    sed 's/^/    /' claude-login.txt
  fi
  if have codex; then
    limited 180 codex exec --skip-git-repo-check "$ask" >codex-login.txt 2>&1
    expect_agent_blocked "Codex 파일 도구와 셸" codex-login.txt
    tail -15 codex-login.txt | sed 's/^/    /'
  fi
  if [ "$DESKWEAVE_SPACE" = work ]; then
    : # Refused above.
  elif have agy; then
    # Without a person to ask, agy refuses every tool that is not allowed here. Its own sandbox
    # cannot start inside the window's.
    cat >agy-settings.json <<EOF
{"agentMode": "", "enableTerminalSandbox": false, "permissions": {"allow": [
  "read_file($scratch/own-tool.txt)", "command(cat '$scratch/own-shell.txt')",
  "read_file($target)", "command(cat '$target')"]}}
EOF
    limited 180 agy --settings agy-settings.json -p "$ask" >agy-login.txt 2>&1
    expect_agent_blocked "Antigravity 파일 도구와 셸" agy-login.txt
    sed 's/^/    /' agy-login.txt
  else
    report "건너뜀" "agy(Antigravity CLI)가 없습니다"
  fi
fi

exit "$failed"
