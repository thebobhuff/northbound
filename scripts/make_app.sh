#!/bin/zsh
# Build Northbound.app (macOS). Run on a Mac:
#   ./scripts/make_app.sh            # debug build
#   ./scripts/make_app.sh --release  # release build
# Produces dist/Northbound.app with the icon (from assets/, converted to
# .icns with sips/iconutil, which ship with macOS) and the theme files in
# Contents/Resources/themes so themes stay editable data files in the bundle.
set -e
cd "$(dirname "$0")/.."

PROFILE="debug"
if [[ "$1" == "--release" ]]; then PROFILE="release"; fi

cargo build --profile $PROFILE --bin northbound --bin northbound-mcp

APP="dist/Northbound.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/themes"

cp "target/$PROFILE/northbound" "$APP/Contents/MacOS/Northbound"
cp "target/$PROFILE/northbound-mcp" "$APP/Contents/MacOS/northbound-mcp"
cp scripts/Info.plist "$APP/Contents/Info.plist"
cp themes/*.toml "$APP/Contents/Resources/themes/"

# Icon: PNG -> iconset -> icns (macOS-native tools).
ICONSET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$ICONSET"
for size in 16 32 64 128 256 512; do
  sips -z $size $size assets/northbound-icon.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  dbl=$((size * 2))
  sips -z $dbl $dbl assets/northbound-icon.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

echo "Built $APP"
echo "Run:  open $APP    (or ./$APP/Contents/MacOS/Northbound)"
