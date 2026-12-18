#!/bin/sh
# Номер Sema Desk — тот же порядок, что у Sema Server и Sema Agent:
# «главная.младшая» из VERSION и номер выпуска — сколько раз main менялась
# после последней правки VERSION (по первому родителю: одно слияние — один
# выпуск). Сборка не из чистой main получает «-dev»; выпуск в CI ставит
# SEMA_RELEASE=1.
set -eu
cd "$(dirname "$0")"
base=$(tr -d ' \t\r\n' < VERSION)
since=$(git log -1 --first-parent --format=%H -- VERSION 2>/dev/null || true)
if [ -z "$since" ]; then
	echo "$base.0-dev"
	exit 0
fi
v="$base.$(git rev-list --count --first-parent "$since..HEAD")"
if [ "${SEMA_RELEASE:-}" != 1 ]; then
	if [ -n "$(git status --porcelain --untracked-files=no)" ] || [ "$(git branch --show-current)" != main ]; then
		v="$v-dev"
	fi
fi
echo "$v"
