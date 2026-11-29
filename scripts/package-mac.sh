#!/bin/sh
# Builds the Mark II.app bundle and MarkII-vX.Y.Z-macos-x64.zip in dist/.
#   sh scripts/package-mac.sh
# Unsigned: the first time, right-click the app and pick "Abrir".
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=13.0
# release build: no "beta (teste)" badge
export MARKII_RELEASE=1

ver=$(grep -m1 '^version' crates/markii-gpui/Cargo.toml | cut -d'"' -f2)
echo "Mark II v$ver"
cargo build --release -p markii-gpui --target x86_64-apple-darwin
bin=target/x86_64-apple-darwin/release/markii
[ -f "$bin" ] || { echo "binary missing: $bin"; exit 1; }

app="dist/Mark II.app"
rm -rf "$app" dist/MarkII-v$ver-macos-x64.zip
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/markii"
strip "$app/Contents/MacOS/markii"
sed "s/@VERSION@/$ver/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
cp src-tauri/icons/icon.icns "$app/Contents/Resources/icon.icns"
# ad-hoc signature: enough for the app to open after right-click > Abrir
codesign --force --deep --sign - "$app"
(cd dist && ditto -c -k --keepParent "Mark II.app" "MarkII-v$ver-macos-x64.zip")
echo "dist/MarkII-v$ver-macos-x64.zip"
