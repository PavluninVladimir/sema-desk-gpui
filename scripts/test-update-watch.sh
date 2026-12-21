#!/bin/sh
# Проверяем сторож на временной паре приложений, без обновления Desk.
set -eu
watch=$(cd "$(dirname "$0")" && pwd)/update-watch.sh
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
for mode in ok keychain crash stuck wrong; do
  dir="$root/$mode"
  stage="$dir/stage"
  app="$dir/SemaDesk.app"
  prev="$stage/prev.app"
  export dir mode
  mkdir -p "$prev/Contents/MacOS" "$app/Contents/MacOS"
  cat > "$app/Contents/MacOS/sema-desk" <<'EOF'
#!/bin/sh
case "$mode" in
  ok) touch "$dir/update-ok";;
  keychain)
    echo "$$" > "$dir/update-keychain"
    sleep 2
    rm -f "$dir/update-keychain"
    touch "$dir/update-ok";;
  crash) exit 1;;
  stuck) exec sleep 6;;
  wrong) echo 1 > "$dir/update-keychain"; exec sleep 6;;
esac
EOF
  printf '%s\n' '#!/bin/sh' 'touch "$dir/rolled"' > "$prev/Contents/MacOS/sema-desk"
  chmod +x "$app/Contents/MacOS/sema-desk" "$prev/Contents/MacOS/sema-desk"
  sh "$watch" 2147483640 "$app" "$prev" "$dir/update-ok" "$stage" 1
  case "$mode" in
    ok|keychain) test ! -e "$stage" && test ! -e "$dir/rolled" || exit 1;;
    *) i=0
       while [ ! -f "$dir/rolled" ] && [ "$i" -lt 20 ]; do sleep 0.1; i=$((i+1)); done
       test -f "$dir/rolled"
       test -d "$stage/SemaDesk.failed.app";;
  esac
  test ! -e "$dir/update-keychain"
  echo "ok $mode"
done
