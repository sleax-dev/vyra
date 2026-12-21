# Evrensel Yapay Zekâ ↔ Vyra Entegrasyonu (Analiz & Mimari Plan)

Bu belge, herhangi bir yapay zekâ istemcisinin (Antigravity, Claude Code, Gemini CLI, opencode, Qwen Code, Cursor, Goose vb.) **Vyra uygulamasında hangi yapay zekâ seçili olursa olsun** Vyra'ya bağlanıp masaüstü/manuel işlemleri güvenle yürütebilmesi için yapılan analizi ve mimari tasarımı özetler.

---

## 1. Mevcut Durum Analizi

### Halihazırda çalışan parçalar
- **`vyra-mcp`** (`~/.local/share/vyra/bin/vyra-mcp`): Standart stdio MCP sunucusudur; `monitors`, `windows`, `focus_window`, `window_action`, `clipboard`, `snapshot`, `screenshot`, `click`, `hover`, `drag`, `type_text`, `key`, `scroll`, `open`, `media`, `system`, `memory`, `wait`, `code`, `projects`, `consult`, `listen` araçlarını sunar.
- **Süreçler arası masaüstü koruması (`vyra_core::guard::DesktopClaim` / `runtime.lock`)**: Birden fazla `vyra-mcp` süreci (ör. Vyra uygulamasının içindeki Claude oturumu + Antigravity + harici Claude Code oturumu) aynı anda çalışsa bile fare/klavye eylemleri sıraya girer ve çakışmaz.
- **Canlı imleç efekti ve anında devralma (`vyra_core::cursor_fx`)**: Harici bir AI `vyra-mcp` üstünden tıklama/sürükleme yaptığında telemetri UDP üzerinden `vyra-app` katmanına gider; canlı imleç izi + "Vyra" rozeti çalışır ve kullanıcı fiziksel fareye dokunduğunda `yield_stamp` harici çağrıyı da durdurur.
- **Ortak durum ve güvenlik kapıları**: `focus`, `windows.json`, `memory.json`, `confirm/pending.txt` (fiziksel onay kartı) aynı veri dizininden (`~/.local/share/vyra/`) paylaşılır.

### Tespit edilen 6 eksiklik
1. **`vyra-app` içinde yerel kontrol RPC'si yok**: Harici yapay zekâlar veya betikler, çalışan `vyra-app` uygulamasına yüksek seviye bir görev ("Vyra'ya yaptır: ...") gönderip sonucu bekleyemiyor, durumu sorgulayamıyor veya çalışan görevi durduramıyordu.
2. **`vyra-mcp` tarafında delegasyon araçları ve CLI komutları yok**: `vyra_delegate`, `vyra_status`, `vyra_stop` MCP araçları ve MCP'siz ortamlar için `vyra-mcp send / status / stop` CLI alt komutları eksikti.
3. **Öz-yineleme ve kilitlenme (deadlock) riski**:
   - `vyra-app` kendi ses ajanı için `vyra-mcp` başlattığında bu iç ajan `vyra_delegate` çağırırsa kendisine sonsuz döngü oluşturabilirdi.
   - Harici `vyra-mcp`, `vyra_delegate` sırasında `runtime.lock` tutsaydı `vyra-app`'in iç `vyra-mcp` süreci kilit beklerken kilitlenirdi.
4. **Antigravity ve toplu kurulum desteği eksik**: `vyra-mcp connect` listesinde `antigravity` (`~/.gemini/config/mcp_config.json`) ve kurulu tüm istemcileri tek seferde bağlayan `all` hedefi yoktu; yerel makinede ne Claude Code ne de Antigravity `vyra` MCP'sine bağlıydı.
5. **Yapay zekâlara evrensel yönlendirme kuralları ve beceri (skill) eksik**: Claude Code, Antigravity ve diğer istemciler, kullanıcının manuel yapması gerekecek adımlarda doğrudan Vyra'yı devreye sokmaları gerektiğini bilmiyordu.
6. **Harici görevlerde istenmeyen mikrofon tetiklemesi**: Harici RPC'den gelen görev bittiğinde sesli devam dinleme penceresi (`engage_notify`) açılmamalıdır; aksi hâlde arka planda mikrofon dinlemeye geçer.

---

## 2. Çift Katmanlı Evrensel Mimari

Entegrasyon **iki tamamlayıcı mod** sunar; her ikisi de **Vyra uygulamasında seçili olan yapay zekâdan bağımsızdır** (ör. Vyra App'te Claude Code seçiliyken Antigravity'den her iki mod da sorunsuz çalışır):

```text
  [Antigravity]   [Claude Code]   [Gemini CLI]   [opencode / Cursor / Qwen]   [Terminal / Script]
        │               │              │                     │                         │
        └───────────────┴──────────────┴──────────┬──────────┘                         │
                                                  ▼                                    │
                                     vyra-mcp (stdio MCP)  ◄─── vyra-mcp send/status ──┘
                                       │                │
            ┌──────────────────────────┘                └──────────────────────────┐
            ▼ (Mod A: Doğrudan Kontrol)                                            ▼ (Mod B: Görev Devretme)
   vyra-body / OS API / AT-SPI2 / KWin                                  vyra_core::control (127.0.0.1 + token)
   • runtime.lock tek yazıcı koruması                                              │
   • cursor_fx canlı imleç izi + farede durdur                                     ▼
   • Vyra App kapalı veya başka AI seçili olsa da çalışır               vyra-app Control RPC Sunucusu
                                                                        • Dinamik ada (pill) durumu gösterir
                                                                        • 0-token yerel hızlı yol (~15 ms)
                                                                        • Vyra App'in arka plan ajanını sürer
                                                                        • history.jsonl'e kaydeder, yanıtı döner
```

### Mod A — Doğrudan Masaüstü Kontrolü (Aktif AI beyin, Vyra el/göz)
- Aktif AI (Antigravity, Claude Code vb.) hassas adım adım kontrol gerektiğinde (ör. tarayıcıda test tıklama, arayüz inceleme, ekran görüntüsü + AT-SPI `snapshot`, pencere taşıma, pano, medya) doğrudan `vyra` MCP araçlarını çağırır.
- Vyra uygulamasında hangi AI seçili olduğunun **hiçbir önemi yoktur**; hatta `vyra-app` kapalı olsa bile çekirdek araçlar çalışmaya devam eder.

### Mod B — Yüksek Seviye Görev Devretme (`vyra_delegate` / `vyra-mcp send`)
- Kullanıcı *"Vyra'ya yaptır: ..."* dediğinde ya da aktif AI kendi bağlamını/kotası şişirmeden bir masaüstü işini Vyra'ya devretmek istediğinde `vyra_delegate(task=...)` çağırır.
- İstek, yalnız yerel makineye (`127.0.0.1`) bağlı, 32 karakter rastgele jetonla korunan (`control.json`, `0600`) çapraz platform (Linux/macOS/Windows) TCP NDJSON kapısı üzerinden `vyra-app`'e iletilir.
- `vyra-app`:
  1. İşi yerel 0-token hızlı yolda (uygulama açma, medya, saat, pencere) yapabiliyorsa ~15 ms içinde tamamlar.
  2. Ajan gerekiyorsa paneli (pill) görünür kılar, mevcut Vyra oturumunda görevi yürütür, sonucu `history.jsonl`'e yazar (kaynak etiketiyle) ve metin yanıtını çağıran AI'ya geri döndürür.
  3. Harici görev sonunda mikrofon devam dinleme penceresini **açmaz**.

---

## 3. Güvenlik ve Çakışma Korumaları

1. **Jetonlu yerel kapı (`control.json`, `0600`)**: `0700` veri dizini içinde atomik yazılır, her istekte jeton doğrulanır, 64 KiB satır sınırı uygulanır, çıkışta temizlenir.
2. **Öz-yineleme engeli**:
   - `vyra-app`, kendi başlattığı ajan süreçlerine (`ClaudeStream` ve ACP `Bridge`) `VYRA_INTERNAL=1` ortam değişkenini enjekte eder ve iç `vyra-mcp`'ye `--internal` bayrağını verir.
   - `ClaudeStream` ek olarak `mcp__vyra__vyra_delegate` ve `mcp__vyra__vyra_stop` araçlarını `--disallowedTools` listesine ekler.
   - İç oturumdaki `vyra-mcp`, delegasyon çağrısını kod düzeyinde reddeder.
3. **Kilitlenme (deadlock) engeli**: `vyra_delegate` ve `vyra_stop`, `runtime.lock` (`act!`) tutmaz; böylece `vyra-app`'in iç `vyra-mcp` süreci masaüstü kilidini serbestçe alabilir.
4. **Fiziksel onay kapısı**: `confirm/pending.txt` aktifken `vyra_delegate` de durdurulur; model onay kartını atlatamaz.
5. **Canlı durdurma**: Kullanıcı fiziksel fareye dokunduğunda, `Esc+Esc` bastığında veya `vyra_stop` çağrıldığında hem harici hem dâhili eylemler durur.

---

## 4. Çoklu İstemci Bağlantı ve Küresel Kural Planı

| Katman | Hedef | Ne yapılır |
| :--- | :--- | :--- |
| **Çekirdek RPC** | `crates/vyra-core/src/control.rs` | Jetonlu loopback TCP NDJSON istemci/sunucu yardımcıları + birim testler |
| **Uygulama RPC** | `crates/vyra-app/src/main.rs` | `control` sunucusu, `dispatch_external` (beklemeli/beklemesiz + kaynak etiketi + sessiz kapanış) |
| **İç oturum yalıtımı** | `crates/vyra-bridge/{src/lib.rs,src/claude.rs}`, `crates/vyra-app/src/wizard.rs` | `VYRA_INTERNAL=1` + `--internal` + `--disallowedTools` |
| **MCP + CLI** | `crates/vyra-mcp/src/{main.rs,connect.rs}` | `vyra_status`, `vyra_delegate`, `vyra_stop` MCP araçları; `send`, `status`, `stop` CLI; `connect antigravity` ve `connect all` |
| **Test & Kurulum** | `cargo test`, `cargo clippy`, `scripts/smoke_mcp.py`, `scripts/install-local.sh` | Tam doğrulama + yerel kurulum + servis yeniden başlatma (GitHub'a push yok) |
| **MCP Kayıtları** | `~/.gemini/config/mcp_config.json`, Claude Code (`--scope user`) | `vyra-mcp connect antigravity --yes` ve `vyra-mcp connect claude --yes` (mevcut `desktop` vb. korunur) |
| **Küresel Beceri** | `~/.agents/skills/vyra-control/SKILL.md` ve `~/.claude/skills/vyra-control/SKILL.md` | Tüm istemciler için tek karar matrisi (doğrudan araçlar vs `vyra_delegate` vs CLI) |
| **Küresel Kurallar** | `~/.claude/CLAUDE.md`, `~/.gemini/GEMINI.md`, `SleaxBeyin/🔮 850-Companion/Kurallar.md` | Manuel adımlarda kullanıcıyı yormadan Vyra'yı devreye alma kuralı |
