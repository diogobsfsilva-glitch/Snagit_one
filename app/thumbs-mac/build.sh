#!/bin/sh
# Compila a extensão de Quick Look (miniaturas no Finder), universal, e assina-a
# (com o certificado de APPLE_SIGNING_IDENTITY se existir; senão, assinatura local «-»).
# O Tauri corre-o antes de empacotar (tauri.macos.conf.json → beforeBundleCommand), a partir de app/.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/build/RecorteMiniaturas.appex"
rm -rf "$out"
mkdir -p "$out/Contents/MacOS"
cp "$here/Info.plist" "$out/Contents/Info.plist"
# Universal (Apple Silicon e Intel), como a app no CI.
for arch in arm64 x86_64; do
  swiftc -O -parse-as-library -application-extension \
    -module-name RecorteMiniaturas \
    -target "$arch-apple-macos14.0" \
    -framework QuickLookThumbnailing -framework ImageIO \
    -Xlinker -e -Xlinker _NSExtensionMain \
    "$here/ThumbnailProvider.swift" -o "$here/build/miniaturas-$arch"
done
lipo -create "$here/build/miniaturas-arm64" "$here/build/miniaturas-x86_64" -output "$out/Contents/MacOS/RecorteMiniaturas"
rm -f "$here/build/miniaturas-arm64" "$here/build/miniaturas-x86_64"
codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" \
  --entitlements "$here/miniaturas.entitlements" "$out"
echo "miniaturas: $out"
