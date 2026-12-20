#!/usr/bin/env bash
# Vyra'yı bu kullanıcıya kurar: sürüm derlemesi, ~/.local/share/vyra/bin, uygulama menüsü girdisi.
# Kökte çalıştırma gerekmez; sistem dosyasına dokunmaz. Kaldırmak için: scripts/install-local.sh --remove
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="${XDG_DATA_HOME:-$HOME/.local/share}/vyra/bin"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps/vyra.png"
if [ "${1:-}" = "--remove" ]; then
  rm -rf "$BIN" "$APPS/vyra.desktop" "$APPS/vyra-mcp.desktop" "$ICON"; echo "Kaldırıldı (ayarlar ve modeller ~/.local/share/vyra içinde kaldı)."; exit 0
fi
# Vulkan araçları varsa konuşma tanıma ekran kartında (~10 kat hızlı); yoksa işlemcide.
FEAT=()
if command -v glslc >/dev/null && [ -f /usr/include/vulkan/vulkan.h ]; then FEAT=(--features vyra-app/gpu); fi
# libclang yoksa whisper-rs-sys'in hazır bağlamalarını kullan (bindgen gerekmez).
if ! ldconfig -p 2>/dev/null | grep -q 'libclang' && [ -z "${LIBCLANG_PATH:-}" ]; then export WHISPER_DONT_GENERATE_BINDINGS=1; fi
cargo build --release -p vyra-app -p vyra-mcp "${FEAT[@]}"
mkdir -p "$BIN" "$APPS" "$(dirname "$ICON")"
install -m755 target/release/vyra-app target/release/vyra-mcp "$BIN/"
install -m644 crates/vyra-app/icons/icon.png "$ICON"
cat > "$APPS/vyra.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Vyra
GenericName=Sesli yapay zekâ asistanı
Comment=Sesinle bilgisayarını kullan
Exec=$BIN/vyra-app
Icon=vyra
Terminal=false
Categories=Utility;
Keywords=vyra;ses;asistan;yapay zeka;
StartupWMClass=vyra-app
X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2
DESK
# Ajanın ekran aracı (menüde görünmez): KWin'den hızlı ekran görüntüsü izni için.
cat > "$APPS/vyra-mcp.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Vyra ekran aracı
Exec=$BIN/vyra-mcp
NoDisplay=true
X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2
DESK
update-desktop-database "$APPS" 2>/dev/null || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
if command -v systemctl >/dev/null && systemctl --user is-active --quiet vyra.service 2>/dev/null; then
  systemctl --user restart vyra.service
fi
echo "Kuruldu: uygulama menüsünde \"Vyra\" diye aratabilirsin ($BIN/vyra-app)."
