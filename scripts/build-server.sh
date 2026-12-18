#!/bin/sh
# Собирает Sema Server для Sema Desk. Сервер живёт в своём репозитории
# (sema), здесь его кода нет: сборка берёт исходники оттуда и кладёт
# готовый файл в build/server/sema-server.
#
# Откуда брать исходники:
#   SEMA_SERVER_SRC=/путь/к/sema  — рабочая копия на диске (разработка);
#   иначе клон SEMA_SERVER_REPO (по умолчанию GitHub) на версии из server.ref.
# SEMA_SERVER_TAGS — метки сборки Go. Когда в sema появится сборка без
# Web, сюда встанет её метка; пока сервер едет вместе с Web.
# SEMA_SERVER_OUT — куда положить файл (по умолчанию build/server/sema-server);
# GOOS/GOARCH — как обычно у go build, для универсального приложения.
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)
out="$root/build/server"
mkdir -p "$out"
bin=${SEMA_SERVER_OUT:-$out/sema-server}

ref=$(grep -v '^#' server.ref | grep -v '^[[:space:]]*$' | head -n 1 | tr -d ' \t\r')
repo=${SEMA_SERVER_REPO:-https://github.com/PavluninVladimir/sema.git}
tags=${SEMA_SERVER_TAGS:-}

if [ -n "${SEMA_SERVER_SRC:-}" ]; then
	src="$SEMA_SERVER_SRC"
	from="рабочая копия $src"
else
	src="$root/build/server-src"
	if [ ! -d "$src/.git" ]; then
		git clone --quiet --no-checkout "$repo" "$src"
	fi
	# Ветка или метка — по имени; не нашлась — так и сказать, а не собирать
	# что попало: запасной общий fetch кладёт в FETCH_HEAD первую ветку.
	if ! git -C "$src" fetch --quiet origin "$ref" 2>/dev/null; then
		git -C "$src" fetch --quiet origin
		git -C "$src" rev-parse --verify --quiet "$ref^{commit}" >/dev/null ||
			{ echo "в $repo нет «${ref}» (server.ref): ветка удалена или не опубликована" >&2; exit 1; }
		git -C "$src" checkout --quiet --detach "$ref"
	else
		git -C "$src" checkout --quiet --detach FETCH_HEAD
	fi
	from="$repo @ $ref ($(git -C "$src" rev-parse --short HEAD))"
fi

[ -d "$src/server/cmd/sema" ] || { echo "нет $src/server/cmd/sema — это не репозиторий sema" >&2; exit 1; }

version=$(cd "$src/server" && ./version.sh 2>/dev/null || echo "0.0.0-dev")
echo "Sema Server $version из: $from"
(
	cd "$src/server"
	CGO_ENABLED=0 go build -trimpath -tags "$tags" \
		-ldflags "-s -w -X github.com/PavluninVladimir/sema/server/internal/version.Version=$version" \
		-o "$bin" ./cmd/sema
)
printf '%s\n' "$version" > "$out/VERSION"
echo "готово: $bin"
