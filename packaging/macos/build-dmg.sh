#!/usr/bin/env bash
# Construit « MPC Sampler.app » (universelle Intel + Apple Silicon) et le .dmg, sur un Mac.
# Usage : packaging/macos/build-dmg.sh   (depuis la racine du dépôt)
set -euo pipefail

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP="target/macos/MPC Sampler.app"
DMG="target/macos/MPC-Sampler-${VERSION}.dmg"

rustup target add aarch64-apple-darwin x86_64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

rm -rf target/macos && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/mpc-sampler" \
  target/aarch64-apple-darwin/release/mpc-sampler \
  target/x86_64-apple-darwin/release/mpc-sampler
sed "s/__VERSION__/${VERSION}/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

# Icône
ICONSET=target/macos/AppIcon.iconset
mkdir -p "$ICONSET"
python3 packaging/macos/make-icon.py target/macos/icon-1024.png
for s in 16 32 128 256 512; do
  sips -z $s $s target/macos/icon-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) target/macos/icon-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

# Kit et boucles d'exemple
cp -R examples/kit-acoustique "$APP/Contents/Resources/"
cp examples/*.txt "$APP/Contents/Resources/"

# Signature « ad hoc » (sans compte développeur Apple) : obligatoire pour lancer l'app sur Apple Silicon.
codesign --force --deep --sign - "$APP"

# .dmg avec un raccourci vers Applications
STAGE=target/macos/dmg
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "MPC Sampler" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
echo "Créé : $DMG"
