#!/bin/sh
# Сторож обновления Sema Desk (вшит в приложение, src/update.rs).
# Аргументы: <pid прежнего> <путь к SemaDesk.app> <отложенное прежнее>
#            <файл отметки «Сёма поднялся»> <временная папка> [сколько ждать, с]
# Ждёт выхода прежнего приложения, запускает новое и ждёт отметки. Нет её
# за отведённое время — новое останавливается и уходит в сторону, прежнее
# возвращается на место и запускается. Новое запускается напрямую, а не
# через `open`: так оно получает то же окружение, что прежнее.
pid=$1; app=$2; prev=$3; ok=$4; stage=$5; limit=${6:-120}
bin="$app/Contents/MacOS/sema-desk"
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
"$bin" >/dev/null 2>&1 &
new=$!
i=0
waiting="$(dirname "$ok")/update-keychain"
while :; do
  if [ -f "$ok" ]; then rm -f "$ok" "$waiting"; rm -rf "$stage"; exit 0; fi
  kill -0 "$new" 2>/dev/null || break
  # Время системного диалога не входит в лимит старта сервера.
  if [ ! -f "$waiting" ] || [ "$(cat "$waiting" 2>/dev/null)" != "$new" ]; then
    [ "$i" -lt "$((limit * 2))" ] || break
    i=$((i+1))
  fi
  sleep 0.5
done
rm -f "$waiting"
if kill -TERM "$new" 2>/dev/null; then
  j=0
  while kill -0 "$new" 2>/dev/null && [ "$j" -lt 20 ]; do sleep 0.5; j=$((j+1)); done
  # Не подменять приложение под работающим процессом.
  kill -0 "$new" 2>/dev/null && exit 1
fi
mv "$app" "$stage/SemaDesk.failed.app" && mv "$prev" "$app" || exit 1
"$bin" >/dev/null 2>&1 &
