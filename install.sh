#!/usr/bin/env bash
set -e

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
echo "🌸 Installing / Updating NekoLog (ログニャン) - Anime Linux Log Analyst..."

TARGET_BIN_DIR="$HOME/.local/bin"
TARGET_APP_DIR="$HOME/.local/share/applications"
TARGET_ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/apps"
TARGET_PIXMAP_DIR="$HOME/.local/share/pixmaps"

mkdir -p "$TARGET_BIN_DIR"
mkdir -p "$TARGET_APP_DIR"
mkdir -p "$TARGET_ICON_DIR"
mkdir -p "$TARGET_PIXMAP_DIR"

# 1. Detect best executable source: AppImage or release binary
if [ -f "$DIR/neko-log-v1.AppImage" ]; then
    echo "📦 Installing from AppImage..."
    cp "$DIR/neko-log-v1.AppImage" "$TARGET_BIN_DIR/nekolog"
elif [ -f "$DIR/target/release/nekolog" ]; then
    echo "📦 Installing from release binary..."
    cp "$DIR/target/release/nekolog" "$TARGET_BIN_DIR/nekolog"
else
    echo "🔨 Building release binary..."
    cargo build --release
    cp "$DIR/target/release/nekolog" "$TARGET_BIN_DIR/nekolog"
fi

chmod +x "$TARGET_BIN_DIR/nekolog"

# 2. Copy desktop icon
if [ -f "$DIR/nekolog.png" ]; then
    cp "$DIR/nekolog.png" "$TARGET_ICON_DIR/nekolog.png"
    cp "$DIR/nekolog.png" "$TARGET_PIXMAP_DIR/nekolog.png" 2>/dev/null || true
fi

# 3. Write Desktop Entry with absolute Exec path
cat << EOF > "$TARGET_APP_DIR/nekolog.desktop"
[Desktop Entry]
Name=NekoLog (ログニャン)
GenericName=Anime Linux Log Analyst
Comment=Futuristic Anime-Style Linux Log Analyst with Live Streaming, Analytics, Pattern/IoC Extraction & Reporting
Exec=$TARGET_BIN_DIR/nekolog
Icon=nekolog
Terminal=false
Type=Application
Categories=System;Utility;
Keywords=log;logs;analyst;viewer;journalctl;syslog;dmesg;ioc;analytics;anime;neko;
StartupNotify=true
StartupWMClass=nekolog
EOF

chmod +x "$TARGET_APP_DIR/nekolog.desktop"

# 4. Refresh desktop database
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$TARGET_APP_DIR" 2>/dev/null || true
fi

echo "✨ NekoLog installed/updated successfully!"
echo "📍 Installed Executable: $TARGET_BIN_DIR/nekolog"
echo "🖥️  Desktop Entry: $TARGET_APP_DIR/nekolog.desktop"
echo "🌸 NekoLog is now available in your Application Menu!"
