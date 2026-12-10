# Sourced by dev-app.sh and install.sh.

# make_bundle <binary> <app path> <bundle id> <name> <icon in assets/>
make_bundle() {
  local binary=$1 app=$2 id=$3 name=$4 icon=$5
  local version
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$binary" "$app/Contents/MacOS/murmure"
  cp "assets/$icon.icns" "$app/Contents/Resources/AppIcon.icns"
  # The app shows this one in the Dock while its theme is light.
  if [ -e "assets/${icon}Light.icns" ]; then
    cp "assets/${icon}Light.icns" "$app/Contents/Resources/AppIconLight.icns"
  fi
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleExecutable</key><string>murmure</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict>
</plist>
PLIST
}
