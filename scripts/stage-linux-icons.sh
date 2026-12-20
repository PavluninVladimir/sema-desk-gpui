#!/bin/sh
# Подготовить каталог share внутри пакета, не изменяя рабочий профиль.
set -eu
share=${1:?Укажите каталог share пакета}
src=$(CDPATH= cd -- "$(dirname -- "$0")/../Brand/desktop" && pwd)
icons="$share/icons/hicolor"
mkdir -p "$share/applications" "$icons/scalable/apps"
install -m 644 "$src/sema-desk.desktop" "$share/applications/"
install -m 644 "$src/sema.svg" "$icons/scalable/apps/"
for file in "$src"/*x*/sema.png; do
    size=$(basename "$(dirname "$file")")
    mkdir -p "$icons/$size/apps"
    install -m 644 "$file" "$icons/$size/apps/"
done
