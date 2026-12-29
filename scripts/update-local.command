#!/bin/bash
# Запуск из Finder или терминала. Официальное приложение остаётся на месте.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/go/bin:/usr/local/bin:$PATH"
if [[ -z "${SEMA_SERVER_SRC:-}" && -f build/local-server.path ]]; then
    SEMA_SERVER_SRC=$(cat build/local-server.path)
fi
export SEMA_SERVER_SRC="${SEMA_SERVER_SRC:-$PWD/../sema}"
if [[ ! -d "$SEMA_SERVER_SRC/server/cmd/sema" ]]; then
    echo "Укажите SEMA_SERVER_SRC с путём к исходникам Сёмы."
    exit 1
fi
mkdir -p build
printf '%s\n' "$(cd "$SEMA_SERVER_SRC" && pwd)" >build/local-server.path
unset SEMA_RELEASE
export SEMA_DESK_ARCH=local
export SEMA_DESK_VERSION="$(./version.sh | sed 's/-dev$//')-dev"
dest="$PWD/build/local"
mkdir -p "$dest"
if pgrep -f "^$dest/SemaDesk.app/Contents/MacOS/sema-desk" >/dev/null; then
    echo "Закройте локальную копию Сёмы и повторите обновление."
    exit 1
fi
./scripts/bundle-mac.sh
if [[ -d "$dest/SemaDesk.app" ]]; then
    backup="$dest/previous-$(date +%Y%m%d-%H%M%S).app"
    mv "$dest/SemaDesk.app" "$backup"
fi
if ! mv build/local-stage/SemaDesk.app "$dest/SemaDesk.app"; then
    if [[ -n "${backup:-}" ]]; then mv "$backup" "$dest/SemaDesk.app"; fi
    exit 1
fi
echo "Готово. Закройте запущенную Сёму и откройте $dest/SemaDesk.app"
