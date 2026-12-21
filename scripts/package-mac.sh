#!/bin/sh
# Проверку бинарника и упаковку запускаем после удаления временной связки.
set -eu
cd "$(dirname "$0")/.."
app=build/bundle/SemaDesk.app
dist=build/dist
version=${SEMA_DESK_VERSION:-$(./version.sh)}
server_version=$(cat build/server/VERSION)
if [ "${SEMA_RELEASE:-}" = 1 ]; then
    codesign --verify --deep --strict -R="$(cat macos.requirement)" "$app"
else
    codesign --verify --deep --strict "$app"
fi
said=$("$app/Contents/MacOS/sema-desk" --version)
[ "$said" = "$version" ] || { echo "приложение называет себя $said, а собиралось $version" >&2; exit 1; }
ditto -c -k --keepParent "$app" "$dist/SemaDesk-macos.zip"
(cd "$dist" && shasum -a 256 SemaDesk-macos.zip > SHA256SUMS)
echo "готово: $dist (Desk $version · Server $server_version)"
