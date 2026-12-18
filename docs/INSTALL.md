# Installation guide

Vyra runs on Linux, macOS, and Windows. Download a prebuilt archive from [GitHub Releases](https://github.com/sleax-dev/vyra/releases) or build from source in under a minute.

## AI providers (one-click setup inside Vyra)

You do not need to configure terminal tools manually. During first-run setup (or later in Settings > AI provider), click any missing provider to install it and sign in through your browser:

- **Google Antigravity** (`agy`): works with a free personal Google account (no credit card required). Installs in one click on Linux, macOS, and Windows.
- **Gemini CLI** (`gemini`): works with a free personal Google account with a daily quota (requires Node.js).
- **Claude Code** (`claude`): uses a Claude Pro, Max, or Team subscription.
- **opencode** (`opencode`) and **Goose** (`goose`): free and offline with local Ollama, with no account required.
- **Qwen Code** (`qwen`): works with a free Qwen account via browser sign-in.

Building from source requires Rust 1.80+: https://rustup.rs

## Linux (Arch, Ubuntu/Debian, Fedora)

### 1. System packages

**Arch Linux / EndeavourOS / Manjaro:**
```bash
sudo pacman -S --needed base-devel cmake clang pkgconf webkit2gtk-4.1 gtk3 libayatana-appindicator \
  libxkbcommon alsa-lib wl-clipboard pipewire spectacle \
  vulkan-headers vulkan-icd-loader shaderc # optional: enables Vulkan GPU Whisper
```

**Ubuntu 24.04+ / Debian / Pop!_OS:**
```bash
sudo apt update && sudo apt install -y build-essential cmake clang pkg-config \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
  libxkbcommon-dev libasound2-dev wl-clipboard xclip \
  libvulkan-dev glslc # optional: enables Vulkan GPU Whisper
```

**Fedora 40+:**
```bash
sudo dnf install -y gcc gcc-c++ cmake clang pkgconf-pkg-config \
  webkit2gtk4.1-devel gtk3-devel libayatana-appindicator-gtk3-devel \
  libxkbcommon-devel alsa-lib-devel wl-clipboard \
  vulkan-headers glslc # optional: enables Vulkan GPU Whisper
```

### 2. Input and accessibility permissions (one-time)

Allow Vyra to move the pointer, type, and detect physical mouse touch (`evdev`/`uinput`):
```bash
sudo usermod -aG input "$USER"
```
Log out and log back in once so the `input` group applies.

On Wayland (KDE/GNOME), enable desktop accessibility so Vyra can read UI controls accurately (the setup wizard can toggle this too):
```bash
gsettings set org.gnome.desktop.interface toolkit-accessibility true
```

### 3. Build and install
```bash
git clone https://github.com/sleax-dev/vyra.git
cd vyra
./scripts/install-local.sh
```
`install-local.sh` enables Vulkan GPU Whisper when Vulkan headers and `glslc` are present, then installs `vyra-app`, `vyra-mcp`, the icon, and the desktop entry under `~/.local/share/vyra/bin/`.

### 4. Start at login
Toggle **Start at login** in the setup wizard or **Settings > Display**. On Linux this manages `~/.config/systemd/user/vyra.service` (or `~/.config/autostart/vyra.desktop` when user systemd is unavailable).

## macOS (14.0+ Sonoma / Sequoia, Apple Silicon & Intel)

### 1. Prerequisites
```bash
xcode-select --install
brew install cmake pkg-config
```

### 2. Build from source
```bash
git clone https://github.com/sleax-dev/vyra.git
cd vyra
cargo build --release -p vyra-app -p vyra-mcp
```
Keep `target/release/vyra-app` and `target/release/vyra-mcp` in the same folder.

### 3. Required macOS permissions
Open **System Settings > Privacy & Security** and grant Vyra:
1. **Microphone** for local Whisper speech recognition.
2. **Accessibility** for pointer movement, clicking, shortcuts, AX inspection, and mouse touch handoff (`CGEventTap`).
3. **Screen & System Audio Recording** for screenshots when needed.

### 4. Start at login
Toggle **Start at login** in setup or **Settings > Display**. Vyra manages `~/Library/LaunchAgents/app.vyra.desktop.plist`.

## Windows (10 22H2 / 11 x64)

### 1. Prerequisites
- **Microsoft Edge WebView2 Runtime** (preinstalled on Windows 11).
- **Visual Studio Build Tools 2022** (Desktop development with C++) and **CMake** (when building from source).

### 2. Build from source (PowerShell)
```powershell
git clone https://github.com/sleax-dev/vyra.git
cd vyra
cargo build --release -p vyra-app -p vyra-mcp
```
Place `vyra-app.exe` and `vyra-mcp.exe` in the same folder and launch `vyra-app.exe`.

### 3. Start at login
Toggle **Start at login** in setup or **Settings > Display**. Vyra manages `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Vyra` without administrator rights.

## Troubleshooting

- **Force CPU Whisper on Linux:** launch with `VYRA_CPU=1` to skip Vulkan GPU inference.
- **Switching AI accounts:** click **Sign in or switch account** under **Settings > AI provider**, or say "New chat" to start a fresh session.
