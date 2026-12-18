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
while [ $i -lt $((limit * 2)) ]; do
  if [ -f "$ok" ]; then rm -f "$ok"; rm -rf "$stage"; exit 0; fi
  sleep 0.5; i=$((i+1))
done
kill -TERM "$new" 2>/dev/null
sleep 10
mv "$app" "$stage/SemaDesk.failed.app" && mv "$prev" "$app"
"$bin" >/dev/null 2>&1 &
