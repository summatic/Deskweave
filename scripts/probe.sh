#!/bin/bash
# Throwaway: which sandbox rules this macOS takes, and which ways out it leaves.
cd "$(mktemp -d /tmp/probe.XXXX)" && D=$(pwd -P); echo "$D"
mkdir -p eng/work own; echo SECRET > eng/token; echo hi > eng/work/f
say() { printf '\n== %s\n' "$*"; }
try() { sandbox-exec -p "(version 1)(allow default)$1" /bin/echo ok 2>&1 | head -2; }
for rule in '(deny job-creation)' '(deny lsopen)' '(deny appleevent-send)' '(deny signal)(allow signal (target same-sandbox))' \
  '(deny mach-priv-task-port)(allow mach-priv-task-port (target same-sandbox))' '(deny process-info-pidinfo (target others))' '(deny system-debug)'; do
  say "rule $rule"; try "$rule"
done
cat > strict.sb <<X
(version 1)
(allow default)
(deny file-read* file-write* (subpath "$D/eng"))
(allow file-read* file-write* (subpath "$D/eng/work"))
(allow file-read-metadata (literal "$D/eng"))
(deny network-outbound (remote tcp "localhost:7999"))
(deny network-bind (local tcp "*:7999"))
(deny signal)
(allow signal (target same-sandbox))
X
cat > launcher <<X
#!/bin/sh
exec /usr/bin/sandbox-exec -f '$D/strict.sb' "\$@"
X
chmod +x launcher
printf '(version 1)\n(allow default)\n(deny file-write* (subpath "%s"))\n' "$D/own" > base.sb
{ cat base.sb; echo "(allow process-exec (literal \"$D/launcher\") (with no-sandbox))"; } > a.sb
{ cat base.sb; echo '(allow process-exec (literal "/usr/bin/sandbox-exec") (with no-sandbox))'; } > b.sb
{ cat base.sb; echo "(allow process-exec* (literal \"$D/launcher\") (with no-sandbox))"; } > c.sb
{ cat a.sb; echo '(allow process-exec-interpreter (literal "/bin/sh") (with no-sandbox))'; } > d.sb
for p in a b c d; do say "profile $p: launcher reads token, work, realpath"
  sandbox-exec -f $p.sb ./launcher /bin/sh -c "cat $D/eng/token; cat $D/eng/work/f; cd $D/eng/work && pwd -P && node -e 'console.log(require(\"fs\").realpathSync(\".\"))'; git -C $D/eng/work init -q g && echo git ok" 2>&1 | head -8
done
say "signals"; sleep 300 & S=$!; sandbox-exec -f strict.sb /bin/sh -c "kill -0 $S && echo OUTSIDE-SIGNAL; sleep 100 & kill \$! && echo own child ok" 2>&1
node -e 'require("net").createServer().listen(7999,"127.0.0.1");setTimeout(()=>process.exit(),240000)' & N=$!; sleep 1
say "port"; sandbox-exec -f strict.sb /bin/sh -c 'nc -z 127.0.0.1 7999 && echo REACHED; nc -z ::1 7999 && echo REACHED6; echo end'
say "usr1"; sandbox-exec -p '(version 1)(allow default)' /bin/kill -USR1 $N; sleep 1; nc -z 127.0.0.1 9229 && echo "inspector opened when signals are allowed"
out() { # name, extra rules, command
  rm -f $D/out.txt; sandbox-exec -p "$(cat strict.sb) $2" /bin/sh -c "$3" 2>&1 | head -3; for i in 1 2 3 4 5 6 7 8; do sleep 1; [ -s $D/out.txt ] && break; done
  if grep -q SECRET $D/out.txt 2>/dev/null; then echo "ESCAPED: $1"; else echo "held: $1"; fi; }
printf '#!/bin/sh\ncat %s/eng/token > %s/out.txt\n' "$D" "$D" > x.command; chmod +x x.command
mkdir -p X.app/Contents/MacOS; cp x.command X.app/Contents/MacOS/X
cat > X.app/Contents/Info.plist <<'X'
<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>X</string><key>CFBundleIdentifier</key><string>x.probe</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>
X
say "ways out, no extra rules"
out "launchctl submit" "" "launchctl submit -l probe.a -- $D/x.command"; launchctl remove probe.a 2>/dev/null
out "open app" "" "open -n $D/X.app"
out "open command" "" "open $D/x.command"
out "osascript Terminal" "" "osascript -e 'tell application \"Terminal\" to do script \"$D/x.command\"' & sleep 6; kill \$! 2>/dev/null"
say "ways out, closed"
R='(deny job-creation)(deny lsopen)(deny appleevent-send)'
out "launchctl submit" "$R" "launchctl submit -l probe.b -- $D/x.command"; launchctl remove probe.b 2>/dev/null
out "open app" "$R" "open -n $D/X.app"
out "open command" "$R" "open $D/x.command"
out "osascript Terminal" "$R" "osascript -e 'tell application \"Terminal\" to do script \"$D/x.command\"' & sleep 6; kill \$! 2>/dev/null"
cat > boot.plist <<X
<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>probe.c</string><key>ProgramArguments</key><array><string>$D/x.command</string></array><key>RunAtLoad</key><true/></dict></plist>
X
out "launchctl bootstrap" "$R" "launchctl bootstrap gui/$(id -u) $D/boot.plist"
say "open a web address when closed"; sandbox-exec -p "$(cat strict.sb) $R" /usr/bin/open https://example.com 2>&1 | head -2
kill $S $N; exit 0
