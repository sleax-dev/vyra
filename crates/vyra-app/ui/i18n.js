/* Vyra UI localization (English & Turkish) — plain, concise human copy. */
(() => {
  const DICT = {
    en: {
      // Brand & Rail
      "rail.aria": "Setup steps",
      "rail.step0": "Welcome",
      "rail.step1": "AI provider",
      "rail.step2": "Models",
      "rail.step3": "Projects",
      "rail.step4": "Permissions",
      "rail.step5": "Voice",
      "rail.step6": "Launch",
      "rail.theme": "Accent",
      "rail.appearance": "Theme",
      "rail.lang": "Language",
      "rail.note": "Local voice. Open source.",
      "theme.dark": "Dark",
      "theme.light": "Light",

      // Welcome
      "welcome.title": "Control your computer by voice.",
      "welcome.sub": "A desktop assistant that connects to your own AI account and keeps speech recognition local.",
      "welcome.cap1.t": "Local speech recognition",
      "welcome.cap1.d": "Whisper runs on your machine in 100 languages. Audio never leaves your computer.",
      "welcome.cap2.t": "Automatic setup",
      "welcome.cap2.d": "Vyra detects your apps, monitors, and browser on first launch.",
      "welcome.cap3.t": "Live cursor and instant handoff",
      "welcome.cap3.d": "See every move and click as it happens. Touch your mouse to take back control.",
      "welcome.start": "Start setup",
      "welcome.est": "Takes about a minute",

      // Nav
      "nav.back": "Back",
      "nav.next": "Continue",
      "nav.doneBack": "Go back",
      "nav.applyBar": "Changes take effect in a new connection.",
      "nav.applyBtn": "Apply now",
      "nav.connecting": "Connecting...",
      "nav.connectFail": "Could not connect: {err}",

      // Sidebar (Settings)
      "side.aria": "Settings sections",
      "side.ai": "AI provider",
      "side.models": "Models",
      "side.voice": "Voice",
      "side.screen": "Display",
      "side.projects": "Projects",
      "side.memory": "Memory",
      "side.perms": "Permissions",
      "side.history": "History",

      // AI Provider
      "ai.title": "Choose an AI provider",
      "ai.sub": "Pick an installed tool, or click any missing one to install it. Your account stays in its own app.",
      "ai.ready": "Installed",
      "ai.installable": "Click to install",
      "ai.badge.free": "Free",
      "ai.badge.local": "Local",
      "ai.installBtn": "Install",
      "ai.installing": "Installing...",
      "ai.retry": "Try again",
      "ai.signinBtn": "Sign in or switch account",
      "ai.docsBtn": "Official guide",
      "ai.rescanBtn": "Rescan",
      "ai.installNote": "Installing {name}. This usually takes 10 to 30 seconds...",
      "ai.verifyNote": "Official installer downloaded but NOT run yet:\n{url}\nSHA-256: {sha}\nSize: {bytes} bytes. Review it, then approve to run exactly this file.",
      "ai.approveBtn": "Approve and install",
      "ai.noneFound": "No AI provider installed yet. Pick Google Antigravity above to install and sign in with a free Google account.",
      "ai.desc.antigravity": "Works with a free personal Google account. Installs in one click and signs in through your browser.",
      "ai.desc.gemini": "Works with a free personal Google account with a daily quota. Requires Node.js (npm).",
      "ai.desc.claude": "Uses your Claude Pro, Max, or Team subscription. High accuracy for desktop and coding tasks.",
      "ai.desc.opencode": "Free and offline with Ollama, with no account required. Also supports cloud API keys.",
      "ai.desc.qwen": "Works with a free Qwen account through browser sign-in.",
      "ai.desc.goose": "Open-source assistant that runs locally with Ollama or connects to cloud models.",
      "ai.bridgeTitle": "Other AI tools (MCP bridge)",
      "ai.bridgeSub": "Control Vyra from Antigravity, Claude Code, Cursor, or opencode regardless of which AI is selected above.",
      "ai.bridgeAll": "Connect all installed",
      "ai.bridgeConnected": "Connected",
      "ai.bridgeConnect": "Connect",
      "ai.bridgeDisconnect": "Disconnect",
      "ai.bridgeNotInstalled": "Not installed",

      // Models
      "models.title": "Model tiers",
      "models.sub": "Simple actions run on the light model to stay fast and save usage limits. Harder multi-step tasks step up for one turn.",
      "models.auto": "Automatic",
      "models.autoSub": "Fast model by default, steps up when needed (recommended)",
      "models.manual": "Manual",
      "models.manualSub": "Always use the selected tier",
      "models.maxConsults": "Max escalations per session",
      "models.activeTier": "Active tier",
      "models.light": "Light",
      "models.lightSub": "Everyday actions and quick clicks",
      "models.medium": "Medium",
      "models.mediumSub": "Multi-step tasks and most coding work",
      "models.heavy": "Heavy",
      "models.heavySub": "Hard reasoning tasks (uses more quota)",
      "models.default": "Provider default",
      "models.saved": "Model tiers saved.",
      "models.autoOn": "Automatic routing enabled.",
      "models.manualOn": "Manual mode enabled ({tier}).",
      "models.readErr": "Could not load models: {err}",

      // Projects
      "proj.title": "Projects and instructions",
      "proj.sub": "Skip this if you do not code. Code edits only run inside folders listed here.",
      "proj.add": "Add folder",
      "proj.remove": "Remove",
      "proj.cmds": "Allow shell commands in projects",
      "proj.cmdsSub": "Lets the agent run tests or git. When off, it only reads and edits files.",
      "proj.instr": "Custom instructions",
      "proj.instrPh": "Example: Keep replies brief. Ask before deleting files.",

      // Permissions
      "perms.title": "System permissions",
      "perms.sub": "Permissions needed to see your screen and move the pointer. Nothing changes without your approval.",
      "perms.grant": "Grant",
      "perms.ready": "Ready",
      "perms.failed": "Failed",

      // Voice
      "voice.title": "Voice and speech model",
      "voice.sub": "Speech runs locally with Whisper. Use Large v3 Turbo if you have a GPU, or Small on standard laptops.",
      "voice.always": "Always listen",
      "voice.alwaysSub": "Starts listening on launch and wakes only on \"{wake}\"",
      "voice.aec": "Echo cancellation (PipeWire WebRTC)",
      "voice.aecSub": "Filters speaker audio out of Vyra's mic without changing Discord or system defaults.",
      "voice.aecOn": "Echo cancellation enabled for Vyra's microphone.",
      "voice.aecOff": "Echo cancellation disabled.",
      "voice.wake": "Wake phrase",
      "voice.wakeSub": "Vyra wakes only when it hears this phrase. You can change it to any word.",
      "voice.reset": "Default",
      "voice.wakeSaved": "Wake phrase saved as \"{wake}\".",
      "voice.followup": "Follow-up window",
      "voice.followupSub": "Time after a reply when you can speak again without saying \"{wake}\"",
      "voice.fu0": "Off · always say {wake}",
      "voice.fu6": "6 seconds · closes fast",
      "voice.fu10": "10 seconds · balanced",
      "voice.fu15": "15 seconds · smooth flow (recommended)",
      "voice.fu25": "25 seconds · long back-to-back tasks",
      "voice.lang": "Speech language",
      "voice.langAuto": "Auto-detect",
      "voice.mic": "Microphone",
      "voice.micSys": "System default",
      "voice.installed": "Installed",
      "voice.recGpu": "Best · GPU",
      "voice.recCpu": "Recommended",
      "voice.downloading": "Downloading speech model and noise filter (SHA-256 verified)...",
      "voice.verified": "Verified and saved.",
      "voice.downloadErr": "Download failed: {err}",
      "voice.optional": "You can also skip this for now and type commands.",
      "voice.vadOk": "Noise filter (0.9 MB) downloaded and verified.",

      // Screen & Appearance
      "screen.title": "Display and appearance",
      "screen.sub": "Vyra sees all your monitors. Pin the top bar to one display or let it follow your active window.",
      "screen.pillPos": "Top bar monitor",
      "screen.vision": "Screen visibility",
      "screen.visAll": "All monitors (recommended)",
      "screen.visActive": "Active monitor only",
      "screen.visPill": "Top bar monitor only",
      "screen.speed": "Action speed",
      "screen.spdDelib": "Deliberate",
      "screen.spdDelibSub": "Smooth glide, easy to watch",
      "screen.spdBal": "Balanced",
      "screen.spdBalSub": "Fast and steady",
      "screen.spdFast": "Fast",
      "screen.spdFastSub": "Snappy response (recommended)",
      "screen.appearance": "Appearance",
      "screen.appearanceSub": "Switch between dark and light surfaces",
      "screen.uiLang": "Interface language",
      "screen.uiLangSub": "Updates menus, setup, and labels immediately",
      "screen.accent": "Accent color",
      "screen.accentSub": "Applies to controls, top bar, and live cursor trail",
      "screen.cursorFx": "Live cursor trail and touch handoff",
      "screen.cursorFxSub": "Shows a clean trail and Vyra tag while acting. Touch your mouse to stop.",
      "screen.autostart": "Start at login",
      "screen.autostartSub": "Launch quietly in the background on boot (Linux, macOS, Windows)",
      "screen.monAuto": "Automatic · follow active monitor",
      "screen.monPrimary": "Primary · main system display",
      "screen.monPortrait": "Portrait",
      "screen.monLandscape": "Landscape",
      "screen.monLeft": "Left",
      "screen.monRight": "Right",
      "screen.monMain": "Primary",
      "screen.monDetected": "{n} display(s) detected. Click one to pin the top bar.",
      "screen.monPinnedAuto": "Top bar now follows the active monitor.",
      "screen.monPinnedPrimary": "Top bar pinned to the primary display.",
      "screen.monPinnedOne": "Top bar pinned to {name}.",
      "screen.visNoteAll": "Vyra can see all displays.",
      "screen.visNoteActive": "Vyra sees only the active display.",
      "screen.visNotePill": "Vyra sees only the top bar display.",
      "screen.spdSaved": "Action speed set to {label}.",
      "screen.fxOn": "Live cursor trail and touch handoff enabled.",
      "screen.fxOff": "Live cursor trail disabled.",
      "screen.autoOn": "Autostart enabled.",
      "screen.autoOff": "Autostart disabled.",
      "screen.accentSaved": "Accent color updated.",

      // Memory
      "mem.title": "Memory and device profile",
      "mem.clear": "Clear memory",
      "mem.sub": "Vyra detects your computer automatically, remembers what you teach it locally, and feeds custom words to Whisper.",
      "mem.profile": "Detected device profile",
      "mem.refresh": "Refresh",
      "mem.loading": "Loading...",
      "mem.vocab": "Speech vocabulary",
      "mem.vocabSub": "Add app names, contacts, or terms Whisper should recognize (comma separated).",
      "mem.vocabPh": "Example: Obsidian, Blender, Notion, Slack",
      "mem.add": "Add",
      "mem.facts": "Saved facts and aliases",
      "mem.keyPh": "Key (example: notes app)",
      "mem.valPh": "Value (example: Obsidian)",
      "mem.save": "Save",
      "mem.delete": "Delete",
      "mem.empty": "Nothing saved yet. Vyra adds preferences automatically as you use it.",
      "mem.count": "{n} saved item(s) active.",

      // History
      "hist.title": "History",
      "hist.clear": "Clear",
      "hist.clearSure": "Click again to confirm",
      "hist.sub": "Your requests and replies are stored only on this computer.",
      "hist.search": "Search history",
      "hist.empty": "No requests yet.",
      "hist.again": "Run again",
      "hist.tag.local": "Instant",
      "hist.tag.agent": "Assistant",
      "hist.tag.stopped": "Stopped",
      "hist.tag.error": "Error",

      // Ready / Finish
      "done.title": "Ready to start",
      "done.scanning": "Scanning your computer...",
      "done.scanned": "Detected: {info}",
      "done.scannedFallback": "Device profile and speech vocabulary are ready.",
      "done.launch": "Launch Vyra",
      "done.starting": "Starting...",
      "done.startingNote": "Connecting to your AI provider and applying startup settings...",
      "done.timeout": "Connection timed out. Make sure you are signed in to your selected AI provider and try again.",
      "done.fail": "Could not start: {err}",
      "done.summary": "{client} · {voice} · {proj}",
      "done.voiceOn": "local voice on",
      "done.voiceOff": "text only",
      "done.noProj": "no projects",
      "done.projN": "{n} project(s)",

      // Pill
      "pill.askPh": "Ask anything...",
      "pill.copy": "Copy",
      "pill.copied": "Copied",
      "pill.stop": "Stop",
    },

    tr: {
      // Marka & Ray
      "rail.aria": "Kurulum adımları",
      "rail.step0": "Hoş geldin",
      "rail.step1": "Yapay zekâ",
      "rail.step2": "Modeller",
      "rail.step3": "Projeler",
      "rail.step4": "İzinler",
      "rail.step5": "Ses",
      "rail.step6": "Başlat",
      "rail.theme": "Vurgu",
      "rail.appearance": "Tema",
      "rail.lang": "Dil",
      "rail.note": "Ses yerel işlenir. Açık kaynak.",
      "theme.dark": "Koyu",
      "theme.light": "Açık",

      // Karşılama
      "welcome.title": "Sesinle bilgisayarını kullan.",
      "welcome.sub": "Kendi yapay zekâ hesabına bağlanan, ses tanımayı bilgisayarında tutan masaüstü asistanı.",
      "welcome.cap1.t": "Yerel ses tanıma",
      "welcome.cap1.d": "Whisper 100 dilde bilgisayarında çalışır. Sesin dışarı gönderilmez.",
      "welcome.cap2.t": "Otomatik kurulum",
      "welcome.cap2.d": "Vyra ilk açılışta kurulu uygulamalarını, ekranlarını ve tarayıcını tanır.",
      "welcome.cap3.t": "Canlı imleç ve anında devir",
      "welcome.cap3.d": "Her hareketi ve tıklamayı görürsün. Fareye dokunduğunda kontrol sana geçer.",
      "welcome.start": "Kuruluma başla",
      "welcome.est": "Yaklaşık 1 dakika sürer",

      // Gezinme
      "nav.back": "Geri",
      "nav.next": "Devam",
      "nav.doneBack": "Geri dön",
      "nav.applyBar": "Değişiklikler yeni bağlantıda geçerli olur.",
      "nav.applyBtn": "Şimdi uygula",
      "nav.connecting": "Bağlanıyor...",
      "nav.connectFail": "Bağlanılamadı: {err}",

      // Ayarlar sol menü
      "side.aria": "Ayarlar bölümleri",
      "side.ai": "Yapay zekâ",
      "side.models": "Modeller",
      "side.voice": "Ses",
      "side.screen": "Görünüm",
      "side.projects": "Projeler",
      "side.memory": "Hafıza",
      "side.perms": "İzinler",
      "side.history": "Geçmiş",

      // Yapay zekâ
      "ai.title": "Yapay zekâ seç",
      "ai.sub": "Kurulu olanı seç veya eksik bir araca tıklayıp tek tıkla yükle. Hesabın kendi aracında kalır.",
      "ai.ready": "Kurulu",
      "ai.installable": "Kurmak için tıkla",
      "ai.badge.free": "Ücretsiz",
      "ai.badge.local": "Yerel",
      "ai.installBtn": "Tek tıkla kur",
      "ai.installing": "Kuruluyor...",
      "ai.retry": "Tekrar dene",
      "ai.signinBtn": "Hesap bağla veya değiştir",
      "ai.docsBtn": "Resmî rehber",
      "ai.rescanBtn": "Yeniden tara",
      "ai.installNote": "{name} kuruluyor. Bu işlem genelde 10 ile 30 saniye sürer...",
      "ai.verifyNote": "Resmî yükleyici indirildi ama HENÜZ çalıştırılmadı:\n{url}\nSHA-256: {sha}\nBoyut: {bytes} bayt. İncele, sonra onaylarsan tam bu dosya çalışır.",
      "ai.approveBtn": "Onayla ve kur",
      "ai.noneFound": "Henüz kurulu yapay zekâ yok. Ücretsiz Google hesabınla başlamak için yukarıdan Antigravity seçebilirsin.",
      "ai.desc.antigravity": "Ücretsiz kişisel Google hesabıyla çalışır. Tek tıkla kurulur, tarayıcıdan giriş yapılır.",
      "ai.desc.gemini": "Ücretsiz kişisel Google hesabıyla günlük kota verir. Node.js (npm) gerekir.",
      "ai.desc.claude": "Claude Pro, Max veya Team aboneliğini kullanır. Masaüstü ve kod işlerinde yüksek doğruluk verir.",
      "ai.desc.opencode": "Ollama ile hesap gerekmeden ücretsiz ve çevrimdışı çalışır. Bulut anahtarlarını da destekler.",
      "ai.desc.qwen": "Ücretsiz Qwen hesabıyla tarayıcıdan giriş yapılarak kullanılır.",
      "ai.desc.goose": "Ollama ile yerelde veya bulut modelleriyle çalışan açık kaynaklı asistan.",
      "ai.bridgeTitle": "Diğer yapay zekâlarla köprü (MCP)",
      "ai.bridgeSub": "Yukarıda hangi yapay zekâ seçili olursa olsun Antigravity, Claude Code, Cursor veya opencode içinden Vyra'yı doğrudan yönet.",
      "ai.bridgeAll": "Kurulu hepsini bağla",
      "ai.bridgeConnected": "Bağlı",
      "ai.bridgeConnect": "Bağla",
      "ai.bridgeDisconnect": "Kopar",
      "ai.bridgeNotInstalled": "Kurulu değil",

      // Modeller
      "models.title": "Model kademeleri",
      "models.sub": "Basit işler hafif modelde hızlı çalışır ve limitini korur. Çok adımlı zor işlerde bir turluğuna üst modele çıkar.",
      "models.auto": "Otomatik",
      "models.autoSub": "Hızlı model çalışır, gerekirse üst kademeye çıkar (önerilen)",
      "models.manual": "Elle",
      "models.manualSub": "Her zaman seçtiğin kademe çalışır",
      "models.maxConsults": "Oturum başına en çok yükseltme",
      "models.activeTier": "Çalışacak kademe",
      "models.light": "Hafif",
      "models.lightSub": "Günlük komutlar ve hızlı tıklamalar",
      "models.medium": "Orta",
      "models.mediumSub": "Çok adımlı işler ve kod görevleri",
      "models.heavy": "Ağır",
      "models.heavySub": "Zor görevler (daha çok limit harcar)",
      "models.default": "Aracın varsayılanı",
      "models.saved": "Model kademeleri kaydedildi.",
      "models.autoOn": "Otomatik mod açıldı.",
      "models.manualOn": "Elle mod açıldı ({tier}).",
      "models.readErr": "Modeller okunamadı: {err}",

      // Projeler
      "proj.title": "Projeler ve talimatlar",
      "proj.sub": "Yazılımcı değilsen bu adımı geçebilirsin. Kod düzenleme yalnız burada eklediğin klasörlerde çalışır.",
      "proj.add": "Klasör ekle",
      "proj.remove": "Kaldır",
      "proj.cmds": "Kod işinde komut çalıştırabilsin",
      "proj.cmdsSub": "Test ve git komutlarına izin verir. Kapalıyken yalnız dosya okur ve düzenler.",
      "proj.instr": "Özel talimatların",
      "proj.instrPh": "Örn: Hep kısa yanıt ver. Dosyaları silmeden önce sor.",

      // İzinler
      "perms.title": "Sistem izinleri",
      "perms.sub": "Ekranı görmek ve imleci yönetmek için gereken izinler. Sen onaylamadan ayar değişmez.",
      "perms.grant": "İzin ver",
      "perms.ready": "Hazır",
      "perms.failed": "Olmadı",

      // Ses
      "voice.title": "Ses ve konuşma modeli",
      "voice.sub": "Ses tanıma Whisper ile yerelde çalışır. Ekran kartın varsa Large v3 Turbo, standart bilgisayarlarda Small uygundur.",
      "voice.always": "Mikrofon hep açık",
      "voice.alwaysSub": "Açılışta dinlemeye başlar ve yalnız \"{wake}\" ile uyanır",
      "voice.aec": "Yankı iptali (PipeWire WebRTC)",
      "voice.aecSub": "Hoparlör sesini Vyra mikrofonundan süzer; Discord ve sistem varsayılanlarına dokunmaz.",
      "voice.aecOn": "Vyra mikrofonu için yankı iptali açıldı.",
      "voice.aecOff": "Yankı iptali kapatıldı.",
      "voice.wake": "Uyanma sözü",
      "voice.wakeSub": "Vyra yalnız bu ifadeyi duyunca uyanır. İstediğin kelimeyi yazabilirsin.",
      "voice.reset": "Varsayılan",
      "voice.wakeSaved": "Uyanma sözü \"{wake}\" olarak kaydedildi.",
      "voice.followup": "Devam dinleme süresi",
      "voice.followupSub": "Yanıt sonrası tekrar \"{wake}\" demeden konuşabileceğin süre",
      "voice.fu0": "Kapalı · her komutta {wake}",
      "voice.fu6": "6 saniye · hızlı kapanır",
      "voice.fu10": "10 saniye · dengeli",
      "voice.fu15": "15 saniye · akıcı kullanım (önerilen)",
      "voice.fu25": "25 saniye · uzun seri işler",
      "voice.lang": "Konuşma dili",
      "voice.langAuto": "Otomatik algıla",
      "voice.mic": "Mikrofon",
      "voice.micSys": "Sistem varsayılanı",
      "voice.installed": "Yüklü",
      "voice.recGpu": "En doğru · GPU",
      "voice.recCpu": "Önerilen",
      "voice.downloading": "Ses modeli ve gürültü filtresi indiriliyor (SHA-256 doğrulamalı)...",
      "voice.verified": "Doğrulandı ve kaydedildi.",
      "voice.downloadErr": "İndirilemedi: {err}",
      "voice.optional": "İstersen bunu sonra seçip şimdilik yazarak kullanabilirsin.",
      "voice.vadOk": "Gürültü filtresi (0,9 MB) indirildi ve doğrulandı.",

      // Görünüm ve Ekran
      "screen.title": "Ekran ve görünüm",
      "screen.sub": "Vyra tüm ekranlarını görür. Üst çubuğu bir ekrana sabitleyebilir veya aktif pencereyi izlemesini seçebilirsin.",
      "screen.pillPos": "Üst panel ekranı",
      "screen.vision": "Ajanın gördüğü ekranlar",
      "screen.visAll": "Tüm ekranlar (önerilen)",
      "screen.visActive": "Yalnız odaktaki ekran",
      "screen.visPill": "Yalnız panelin ekranı",
      "screen.speed": "İşlem hızı",
      "screen.spdDelib": "Kontrollü",
      "screen.spdDelibSub": "Akıcı imleç, kolay takip",
      "screen.spdBal": "Dengeli",
      "screen.spdBalSub": "Hızlı ve kararlı",
      "screen.spdFast": "Hızlı",
      "screen.spdFastSub": "Anında tepki (önerilen)",
      "screen.appearance": "Görünüm teması",
      "screen.appearanceSub": "Koyu veya açık arayüz arasında geç",
      "screen.uiLang": "Arayüz dili",
      "screen.uiLangSub": "Menüleri, kurulumu ve etiketleri anında günceller",
      "screen.accent": "Vurgu rengi",
      "screen.accentSub": "Kontroller, üst panel ve canlı imleç izi bu renge uyarlanır",
      "screen.cursorFx": "Canlı imleç izi ve dokununca duraklat",
      "screen.cursorFxSub": "Çalışırken temiz iz ve Vyra etiketi gösterir. Fareye dokununca durur.",
      "screen.autostart": "Açılışta otomatik başlat",
      "screen.autostartSub": "Bilgisayar açılınca arka planda hazır başlar (Linux, macOS, Windows)",
      "screen.monAuto": "Otomatik · odaktaki ekranı izle",
      "screen.monPrimary": "Ana ekran · sistem birincil ekranı",
      "screen.monPortrait": "Dikey",
      "screen.monLandscape": "Yatay",
      "screen.monLeft": "Sol",
      "screen.monRight": "Sağ",
      "screen.monMain": "Ana",
      "screen.monDetected": "{n} ekran algılandı. Paneli sabitlemek için bir ekrana tıkla.",
      "screen.monPinnedAuto": "Panel artık odaktaki ekranı izliyor.",
      "screen.monPinnedPrimary": "Panel ana ekrana sabitlendi.",
      "screen.monPinnedOne": "Panel {name} ekranına sabitlendi.",
      "screen.visNoteAll": "Vyra tüm ekranları görüyor.",
      "screen.visNoteActive": "Vyra yalnız odaktaki ekranı görüyor.",
      "screen.visNotePill": "Vyra yalnız panelin olduğu ekranı görüyor.",
      "screen.spdSaved": "İşlem hızı: {label}.",
      "screen.fxOn": "Canlı imleç izi ve dokununca duraklatma açıldı.",
      "screen.fxOff": "Canlı imleç izi kapatıldı.",
      "screen.autoOn": "Otomatik başlatma açıldı.",
      "screen.autoOff": "Otomatik başlatma kapatıldı.",
      "screen.accentSaved": "Vurgu rengi güncellendi.",

      // Hafıza
      "mem.title": "Hafıza ve cihaz profili",
      "mem.clear": "Hafızayı temizle",
      "mem.sub": "Vyra bilgisayarını otomatik tanır, öğrettiklerini yerelde saklar ve özel kelimeleri ses tanımaya ekler.",
      "mem.profile": "Algılanan cihaz profili",
      "mem.refresh": "Yenile",
      "mem.loading": "Yükleniyor...",
      "mem.vocab": "Ses tanıma sözlüğü",
      "mem.vocabSub": "Whisper'ın doğru duymasını istediğin uygulama, kişi veya terimleri virgülle ekle.",
      "mem.vocabPh": "Örn: Obsidian, Blender, Notion, Slack",
      "mem.add": "Ekle",
      "mem.facts": "Kayıtlı bilgiler ve takma adlar",
      "mem.keyPh": "Anahtar (örn: not uygulamam)",
      "mem.valPh": "Değer (örn: Obsidian)",
      "mem.save": "Kaydet",
      "mem.delete": "Sil",
      "mem.empty": "Henüz kayıt yok. Kullandıkça öğrettiklerin buraya eklenir.",
      "mem.count": "{n} kayıt etkin.",

      // Geçmiş
      "hist.title": "Geçmiş",
      "hist.clear": "Temizle",
      "hist.clearSure": "Onaylamak için tekrar bas",
      "hist.sub": "İsteklerin ve yanıtların yalnız bu bilgisayarda tutulur.",
      "hist.search": "Geçmişte ara",
      "hist.empty": "Henüz bir istek yok.",
      "hist.again": "Tekrar sor",
      "hist.tag.local": "Hızlı",
      "hist.tag.agent": "Asistan",
      "hist.tag.stopped": "Durduruldu",
      "hist.tag.error": "Hata",

      // Bitiş
      "done.title": "Başlamaya hazır",
      "done.scanning": "Bilgisayarın taranıyor...",
      "done.scanned": "Algılandı: {info}",
      "done.scannedFallback": "Cihaz profili ve ses sözlüğü hazır.",
      "done.launch": "Vyra'yı başlat",
      "done.starting": "Başlatılıyor...",
      "done.startingNote": "Yapay zekâ bağlantısı ve başlangıç ayarları uygulanıyor...",
      "done.timeout": "Bağlantı zaman aşımına uğradı. Seçili yapay zekâ aracında oturumunun açık olduğundan emin ol.",
      "done.fail": "Başlatılamadı: {err}",
      "done.summary": "{client} · {voice} · {proj}",
      "done.voiceOn": "yerel ses açık",
      "done.voiceOff": "yalnız yazı",
      "done.noProj": "proje yok",
      "done.projN": "{n} proje",

      // Panel
      "pill.askPh": "Bir şey iste...",
      "pill.copy": "Kopyala",
      "pill.copied": "Kopyalandı",
      "pill.stop": "Durdur",
    },
  };

  let lang = (navigator.language || "en").toLowerCase().startsWith("tr") ? "tr" : "en";

  function t(key, vars) {
    const table = DICT[lang] || DICT.en;
    let s = table[key] ?? DICT.en[key] ?? key;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) {
        s = s.replaceAll(`{${k}}`, String(v));
      }
    }
    return s;
  }

  function applyDom(root = document) {
    document.documentElement.lang = lang;
    root.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.dataset.i18n);
    });
    root.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
      el.placeholder = t(el.dataset.i18nPlaceholder);
    });
    root.querySelectorAll("[data-i18n-aria]").forEach((el) => {
      el.setAttribute("aria-label", t(el.dataset.i18nAria));
    });
    root.querySelectorAll("[data-lang-btn]").forEach((b) => {
      b.setAttribute("aria-checked", String(b.dataset.langBtn === lang));
    });
  }

  function set(next, notify = true) {
    const norm = String(next || "").toLowerCase() === "tr" ? "tr" : "en";
    lang = norm;
    applyDom();
    if (notify) document.dispatchEvent(new CustomEvent("vyra-lang", { detail: lang }));
  }

  window.VYRA_I18N = { t, applyDom, set, get lang() { return lang; } };
  window.T = t;

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => applyDom());
  } else {
    applyDom();
  }

  const tauri = window.__TAURI__;
  if (tauri?.core?.invoke) {
    tauri.core.invoke("get_settings")
      .then((s) => { if (s?.ui_lang) set(s.ui_lang); })
      .catch(() => {});
  }
  if (tauri?.event?.listen) {
    tauri.event.listen("ui-lang-changed", (e) => { if (e?.payload) set(e.payload); });
  }
})();
