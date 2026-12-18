# Features & Intelligence Design

Vyra is engineered to feel fast, accurate, and personal on **any** user's computer from the very first launch — without hardcoding machine-specific data or burning through AI subscription limits.

---

## 1. Zero-Setup Computer Discovery (Smart Out of the Box)

Every user's desktop is unique. On first launch, Vyra automatically profiles the host computer using local metadata only (never reading personal file contents):

- **OS, desktop environment, and default browser** (Linux `xdg-settings`, macOS LaunchServices, Windows registry).
- **Pinned Dock / Taskbar applications in exact visual order:**
  - Linux: KDE Plasma task manager (`plasma-org.kde.plasma.desktop-appletsrc`), `kdockwrc`, and GNOME Shell (`gsettings favorite-apps`).
  - macOS: `com.apple.dock` plist + `/Applications`.
  - Windows: `Get-StartApps` + pinned Taskbar shortcuts.
- **Installed applications** and top-level project directory names.
- **Dynamic Local Whisper Vocabulary:** Your open windows, pinned apps, commonly misheard technical apps (`OBS`, `VLC`, `Blender`, `Obsidian`, `VS Code`, etc.), and your custom memory terms are injected straight into local Whisper's `initial_prompt` — boosting recognition accuracy for *your* apps at **0 LLM tokens**.

---

## 2. Two-Stage "Start While Speaking" Pre-Execution

Streaming half-spoken sentences to an LLM multiplies API usage 3–4× and causes conflicting steps. Vyra uses a two-stage pipeline instead:

1. **Stage 1 — Zero-Token Local Pre-Execution (~15 ms):**
   - As soon as your leading clause finishes while you continue speaking (e.g. *"Open OBS and switch to the right monitor..."*, *"Bring Discord to front, then open..."*, *"Pause the video and open Spotify"*), Vyra extracts and runs the safe, reversible leading action **locally at 0 LLM tokens**.
   - Negations and destructive verbs (`don't`, `close`, `delete`, `cancel`, `shutdown`, `reboot`, and multilingual equivalents) are strictly blocked from pre-execution.
2. **Stage 2 — Continuity Handoff (Zero Repeated or Forgotten Steps):**
   - If no additional steps follow, the AI model is never even invoked (**0 tokens**).
   - If additional steps follow, Vyra passes `[Vyra already did: ...]` into **one single AI turn** with a multi-step completion contract so every remaining step completes in order without repeating step 1.
   - Additions spoken while Vyra is already executing are queued and merged seamlessly instead of dropped.

---

## 3. Live 60 fps Cursor FX & Instant Touch-to-Yield

When enabled (default **ON**, toggleable in **Settings → Screen**):

- **Smooth Cubic Ease-Out Glide:** Even accessibility (`click(id)`) clicks smoothly glide your cursor onto the target element at 60 fps (`1 - (1-t)³`) before executing with 0-pixel accuracy.
- **Click-Through Visual Overlay:** A transparent, non-focusing overlay renders a tapered theme-colored comet trail, soft micro-sparks, double concentric click ripples, and a frosted-glass **`Vyra`** pill badge positioned neatly below-right of the cursor (auto-flipping near screen edges). When idle, the overlay hides completely (**0% CPU/GPU**).
- **Hardware-Distinguished Touch-to-Yield (`<16 ms`):**
  - Linux `evdev` monitors physical mice while excluding Vyra's `vyra-*` virtual devices.
  - macOS `CGEventTap` ignores events tagged with `kCGEventSourceUserData = 0x56595241`.
  - Windows `WH_MOUSE_LL` ignores `LLMHF_INJECTED` and `dwExtraInfo = 0x56595241`.
  - Touching your physical mouse (≥28 units or clicking) while Vyra is acting immediately cancels the glide before clicking, fades the overlay, stops the turn, and returns control to you.

---

## 4. Semantic Accessibility & Minimal-Impact UI Safety

- **Modal vs. Sidebar vs. Window Close Awareness:** On Linux AT-SPI, Vyra tags modal/popup elements as `dialog><role>`, permanent top-bar layout toggles (such as *"Hide User Profile"* / *"Toggle Sidebar"*) as `toolbar-toggle`, and window corner close buttons as `window-close-button`, while filtering out scrolled-offscreen clutter.
- **Non-Destructive Defaults:** Dismissing a popup/modal uses a single `Escape` (or a `dialog>` close button) without toggling permanent app sidebars or closing tabs/windows.
- **Multi-Tab Media Intelligence:** Reads MPRIS `xesam:title` / `xesam:artist` metadata and detects multi-tab browser mismatches so media controls target the focused tab rather than hijacking a background tab.
- **Pre-Click & Pre-Type Hardware Guards:** Rejects dead-zone (off-monitor) coordinates, self-clicks on Vyra's pill, wrong-window clicks when an `app` guard is passed, and dangerous OS key combos (`Ctrl+Alt+Del`, `Super+L`, `Ctrl+Alt+F1..12`).

---

## 5. Limit Discipline & Smart Multi-Model Routing

- **~5,200-token baseline** (68% smaller than default IDE-oriented agent sessions) via clean `--system-prompt`, disabled coding slash-commands, compact tool schemas, compressed `1280×720` JPEG screenshots, and automatic context rotation after 14 turns or 15 minutes idle.
- **Smart Auto Routing:** Everyday commands run on the fast light tier (e.g. Haiku) or 0-token local path; complex multi-step GUI chains or user correction turns automatically elevate for **that single turn only** to the medium tier (e.g. Sonnet) and immediately drop back to light tier on the next simple command.

---

## 6. Persistent Local Memory & 6 Live Accent Themes

- **Local Memory (`memory.json`, `0600`):** Built-in password/API-key/secret blocker, prompt budget capped at `≤480` characters. Learns app aliases, contacts, preferences, workflows, and custom Whisper vocabulary automatically — fully inspectable and editable in **Settings → Memory**.
- **6 Live Accent Themes:** Indigo, Violet, Cyan, Rose, Amber, and Emerald — synced live across the onboarding wizard, settings, Dynamic Island pill, and 60 fps cursor trail.
