# Sourced by dev-app.sh and install.sh.

# make_bundle <binary> <app path> <bundle id> <name>
make_bundle() {
  local binary=$1 app=$2 id=$3 name=$4
  mkdir -p "$app/Contents/MacOS"
  # Renamed into place so a running copy keeps the file it started from.
  cp "$binary" "$app/Contents/MacOS/murmure.new"
  mv -f "$app/Contents/MacOS/murmure.new" "$app/Contents/MacOS/murmure"
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleExecutable</key><string>murmure</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict>
</plist>
PLIST
}
