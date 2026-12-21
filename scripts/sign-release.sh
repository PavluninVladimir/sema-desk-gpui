#!/bin/bash
# Только подпись. Не собираем и не запускаем поставляемый код в шаге с ключом.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
: "${DESK_MAC_SIGN_P12:?Нет сертификата выпуска Desk}"
: "${DESK_MAC_SIGN_PASSWORD:?Нет пароля сертификата выпуска Desk}"
requirement=$(cat macos.requirement)
fingerprint=$(sed -n 's/^identifier "org\.example\.semadesk\.app" and certificate leaf = H"\([A-F0-9]\{40\}\)"$/\1/p' macos.requirement)
[[ ${#fingerprint} == 40 ]] || { echo "Не задан сертификат Desk" >&2; exit 1; }
app=build/bundle/SemaDesk.app
tmp=$(mktemp -d /private/tmp/desk-sign.XXXXXXXX)
kc="$tmp/sign.keychain-db"
cleanup() {
    security delete-keychain "$kc" 2>/dev/null || true
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'echo "Ошибка подписи, строка $LINENO" >&2' ERR
password=$(openssl rand -hex 32)
printf '%s' "$DESK_MAC_SIGN_P12" | /usr/bin/base64 -D > "$tmp/sign.p12"
unset DESK_MAC_SIGN_P12
# В чистой сессии GitHub Runner список поиска бывает пустым.
# Добавляем временную связку только на одноразовой машине Actions.
if [[ ${GITHUB_ACTIONS:-} == true ]]; then
    search=()
    while IFS= read -r entry; do
        search+=("$entry")
    done < <(security list-keychains -d user | sed -E 's/^[[:space:]]*"//;s/"$//')
fi
security create-keychain -p "$password" "$kc"
if [[ ${GITHUB_ACTIONS:-} == true ]]; then
    security list-keychains -d user -s "$kc" ${search[@]+"${search[@]}"}
fi
security unlock-keychain -p "$password" "$kc"
security import "$tmp/sign.p12" -k "$kc" -P "$DESK_MAC_SIGN_PASSWORD" -T /usr/bin/codesign >/dev/null
unset DESK_MAC_SIGN_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$kc" >/dev/null
if ! security find-identity -p codesigning "$kc" | grep -F "$fingerprint" >/dev/null; then
    echo "Временная связка не содержит ожидаемый сертификат с ключом" >&2
    exit 1
fi
echo "Сертификат найден. Подписываю сервер и приложение."
sign=(/usr/bin/codesign --force --keychain "$kc" --sign "$fingerprint" --timestamp=none --options runtime)
"${sign[@]}" -i org.example.semadesk.server "$app/Contents/MacOS/sema-server"
"${sign[@]}" -r="designated => $requirement" "$app"
codesign --verify --deep --strict -R="$requirement" "$app"
