#!/bin/sh
# Собирает SemaDesk.app и выпуск для GitHub:
#   build/dist/SemaDesk-macos.zip  — приложение (окно + встроенный Sema Server)
#   build/dist/SHA256SUMS          — суммы; по ним приложение проверяет обновление
#
# SEMA_DESK_ARCH=universal (по умолчанию) — arm64 и x86_64 в одном файле,
#   host — только своя архитектура (быстро, для проверки).
# SEMA_DESK_VERSION — номер; по умолчанию из version.sh.
# SEMA_DESK_SIGN — удостоверение для codesign; по умолчанию «-» (ad hoc):
#   подпись нужна хотя бы такая — без неё обновление не встанет.
# Исходники сервера — как у scripts/build-server.sh (SEMA_SERVER_SRC или клон).
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)
version=${SEMA_DESK_VERSION:-$(./version.sh)}
arch=${SEMA_DESK_ARCH:-universal}
sign=${SEMA_DESK_SIGN:--}
bundle_id=${SEMA_DESK_BUNDLE_ID:-org.example.semadesk.app}
work="$root/build/bundle"
dist="$root/build/dist"
app="$work/SemaDesk.app"
rm -rf "$work" "$dist"
mkdir -p "$work" "$dist"

echo "Sema Desk $version ($arch)"
if [ "$arch" = universal ]; then
	targets="aarch64-apple-darwin x86_64-apple-darwin"
	for t in $targets; do
		SEMA_DESK_VERSION="$version" cargo build --release --locked --target "$t"
	done
	GOOS=darwin GOARCH=arm64 SEMA_SERVER_OUT="$work/sema-server-arm64" ./scripts/build-server.sh
	GOOS=darwin GOARCH=amd64 SEMA_SERVER_OUT="$work/sema-server-amd64" ./scripts/build-server.sh
	lipo -create -output "$work/sema-desk" \
		target/aarch64-apple-darwin/release/sema-desk target/x86_64-apple-darwin/release/sema-desk
	lipo -create -output "$work/sema-server" "$work/sema-server-arm64" "$work/sema-server-amd64"
else
	SEMA_DESK_VERSION="$version" cargo build --release --locked
	cp target/release/sema-desk "$work/sema-desk"
	SEMA_SERVER_OUT="$work/sema-server" ./scripts/build-server.sh
fi
server_version=$(cat build/server/VERSION)

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Brand/SemaDesk.icns "$app/Contents/Resources/"
mv "$work/sema-desk" "$work/sema-server" "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key><string>$bundle_id</string>
	<key>CFBundleName</key><string>Сёма</string>
	<key>CFBundleDisplayName</key><string>Сёма</string>
	<key>CFBundleExecutable</key><string>sema-desk</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleIconFile</key><string>SemaDesk.icns</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>SemaServerVersion</key><string>$server_version</string>
	<key>LSMinimumSystemVersion</key><string>12.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

codesign --force --deep --options runtime --sign "$sign" "$app"
codesign --verify --deep --strict "$app"
said=$("$app/Contents/MacOS/sema-desk" --version)
[ "$said" = "$version" ] || { echo "приложение называет себя $said, а собиралось $version" >&2; exit 1; }

ditto -c -k --keepParent "$app" "$dist/SemaDesk-macos.zip"
(cd "$dist" && shasum -a 256 SemaDesk-macos.zip > SHA256SUMS)
echo "готово: $dist (Desk $version · Server $server_version)"
