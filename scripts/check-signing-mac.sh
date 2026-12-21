#!/bin/bash
# Разные бинарники, одна запись. Своя временная связка, без паролей пользователя.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
cleanup() {
    security delete-keychain "$tmp/data.keychain-db" 2>/dev/null || true
    rm -rf "$tmp"
}
trap cleanup EXIT
mkdir "$tmp/scripts"
cp scripts/sign-release.sh "$tmp/scripts"
cat > "$tmp/ext.cnf" <<'EOF'
[req]
distinguished_name=dn
prompt=no
x509_extensions=ext
[dn]
CN=Sema Desk Local Signing Test
[ext]
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
subjectKeyIdentifier=hash
EOF
/usr/bin/openssl req -new -x509 -newkey rsa:3072 -nodes -days 1 -config "$tmp/ext.cnf" -keyout "$tmp/test.key" -out "$tmp/test.crt" 2>/dev/null
/usr/bin/openssl pkcs12 -export -in "$tmp/test.crt" -inkey "$tmp/test.key" -out "$tmp/test.p12" -passout pass:temporary
fingerprint=$(/usr/bin/openssl x509 -in "$tmp/test.crt" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d :)

sed -E "s/[0-9A-F]{40}/$fingerprint/" macos.requirement > "$tmp/macos.requirement"
app="$tmp/build/bundle/SemaDesk.app"
mkdir -p "$app/Contents/MacOS"
cat > "$app/Contents/Info.plist" <<'PLIST'
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>sema-desk</string>
<key>CFBundleIdentifier</key><string>org.example.semadesk.app</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
bin="$app/Contents/MacOS/sema-desk"
clang -Wno-deprecated-declarations -framework Security scripts/keychain-probe.c -o "$app/Contents/MacOS/sema-server"
for action in write read deny; do
    clang -Wno-deprecated-declarations -framework Security -DVERSION=\"$action\" scripts/keychain-probe.c -o "$bin"
    if [[ "$action" != deny ]]; then
        DESK_MAC_SIGN_P12=$(base64 < "$tmp/test.p12") DESK_MAC_SIGN_PASSWORD=temporary bash "$tmp/scripts/sign-release.sh"
        codesign --verify --deep --strict -R="$(cat "$tmp/macos.requirement")" "$app"
        if codesign --verify --deep --strict -R="$(cat macos.requirement)" "$app" 2>/dev/null; then
            echo "Посторонний сертификат прошёл проверку" >&2
            exit 1
        fi
        if [[ "$action" == write ]]; then
            cp "$bin" "$tmp/old"
        elif cmp -s "$tmp/old" "$bin"; then
            echo "Для проверки нужны разные сборки" >&2
            exit 1
        fi
    else
        codesign --force --deep --options runtime --sign - "$app"
        if codesign --verify --deep --strict -R="$(cat "$tmp/macos.requirement")" "$app" 2>/dev/null; then
            echo "Прошла разовая подпись" >&2
            exit 1
        fi
    fi
    "$bin" "$action" "$tmp/data.keychain-db"
done
echo "Связка доступна следующей версии и закрыта для чужой подписи."
