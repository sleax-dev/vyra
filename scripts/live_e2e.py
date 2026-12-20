#!/usr/bin/env python3
"""Canlı uçtan uca test (KDE/Wayland; ekrana dokunur!). Gerçek `vyra-mcp` ile, ayrı bir KWrite penceresinde:
pencere bulma/odaklama, yanlış pencere koruması, yazma, kısayol, gözlem kimliği, ilerleme koruması, kill_app.
Güvenlik: yalnız bu betiğin açtığı KWrite penceresine yazar; her `key` öncesi odağın o pencerede olduğunu doğrular
(değilse durur). shutdown/reboot/sleep/lock ASLA çağrılmaz; kill_app yalnız kendi açtığı kwrite'a.
Kullanım: python3 scripts/live_e2e.py [vyra-mcp yolu]"""
import json, os, subprocess, sys, tempfile, time

BIN = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(name, **a):
    r = call("tools/call", {"name": name, "arguments": a})["result"]
    return bool(r.get("isError")), " | ".join(c.get("text", "<görüntü>") for c in r["content"])
def ok(cond, msg):
    print(("TAMAM  " if cond else "HATA   ") + msg, flush=True)
    if not cond: cleanup(); sys.exit(1)

call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-e2e", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()

# kill_app yalnız bu betiğin açtığı KWrite'ı hedeflemeli: kullanıcının açık KWrite'ı varsa (kaydedilmemiş metin)
# hiçbir şeye dokunmadan dur.
if subprocess.run(["pgrep", "-x", "kwrite"], capture_output=True).returncode == 0:
    print("DURDU  zaten açık bir KWrite var; kaydedilmemiş metni korumak için canlı test çalıştırılmadı.")
    sys.exit(2)

tmp = tempfile.mkdtemp(prefix="vyra-live-")
fname = f"vyra-live-{os.getpid()}.txt"
path = os.path.join(tmp, fname)
open(path, "w").close()
kw = None
def cleanup():
    if kw and kw.poll() is None: kw.terminate()
def focused():
    return next((l for l in tool("windows")[1].split("\n") if "[odakta]" in l), "")
def ensure_focus():
    for _ in range(25):
        if fname in focused(): return True
        time.sleep(0.2)
    return False

kw = subprocess.Popen(["kwrite", path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
ok(ensure_focus(), f"KWrite penceresi açıldı ve odakta ({fname})")
err, t = tool("focus_window", target=fname)
ok(not err and "kwrite" in t.lower(), "focus_window kwrite'ı buldu: " + t[:80])

# Yanlış pencere koruması: var olmayan uygulama adıyla yazma REDDEDİLMELİ, hiçbir şey yazılmamalı.
err, t = tool("type_text", text="YANLIS-PENCERE", app="olmayan-uygulama-xyz")
ok(err and "REDDEDİLDİ" in t, "yanlış pencere koruması yazmayı reddetti")

ok(ensure_focus(), "odak hâlâ KWrite'ta")
err, t = tool("type_text", text="merhaba vyra", app="kwrite")
ok(not err and "tamam" in t, "type_text kwrite'a yazdı: " + t[:70])
ok(fname in focused(), "key öncesi odak doğrulandı")
err, t = tool("key", combo="ctrl+s")
ok(not err, "ctrl+s: " + t[:70])
time.sleep(0.8)
ok(open(path).read().strip() == "merhaba vyra", "dosya içeriği tam olarak yazılan metin: " + repr(open(path).read()))

# Gözlem kimliği ve since (KWrite'ın bulunduğu monitör: parmak izi odak penceresinin bölgesinden alınır)
mon = focused().split("ekran: ")[1].split(" ")[0].strip() if "ekran: " in focused() else None
shot = (lambda **k: tool("screenshot", monitor=mon, **k)) if mon else (lambda **k: tool("screenshot", **k))
err, t = shot()
ok(not err and "gözlem=" in t, "screenshot gözlem kimliği verdi")
obs = t.split("gözlem=")[1].split(" ")[0]
err, t = shot(since=obs)
ok(not err and ("DEĞİŞMEDİ" in t or "gözlem=" in t), "since ile ikinci görüntü: " + ("değişmedi" if "DEĞİŞMEDİ" in t else "ekran değişmiş (saat/animasyon olabilir)"))

# `since` tüm monitörü izler: odak penceresi dışındaki bir değişiklik (bildirim balonu) görüntüyü yeniden getirmeli.
import re
names = re.findall(r"^- (\S+) \(", tool("monitors")[1], re.M)
bases = {}
for n in names:
    _, t0 = tool("screenshot", monitor=n)
    if "gözlem=" not in t0: continue
    base = t0.split("gözlem=")[1].split(" ")[0]
    if "DEĞİŞMEDİ" in tool("screenshot", monitor=n, since=base)[1]: bases[n] = base  # yalnız sabit monitörler
if bases:
    subprocess.run(["notify-send", "-t", "8000", "Vyra canlı test", "since bildirim denemesi"], check=False)
    time.sleep(1.5)
    changed = [n for n, b in bases.items() if "DEĞİŞMEDİ" not in tool("screenshot", monitor=n, since=b)[1]]
    ok(bool(changed), f"odak dışı değişiklik (bildirim) since ile görüntüyü yeniden getirdi: {changed or 'hiçbir sabit monitörde görünmedi'}")
else:
    print("BİLGİ  sabit monitör yok; bildirim denemesi atlandı")

# İlerleme koruması: ekranı değiştirmeyen 3 eylemden sonra uyarı.
stuck = False
cur = obs
for i in range(9):
    ok(fname in focused(), f"Escape öncesi odak KWrite ({i+1})")
    tool("key", combo="Escape")
    err, t = shot(since=cur)
    if "gözlem=" in t: cur = t.split("gözlem=")[1].split(" ")[0]
    stuck = stuck or "İLERLEME YOK" in t
    print("  döngü", i + 1, t[:60].replace("\n", " "), flush=True)
ok(stuck, "ilerleme koruması: etkisiz eylemlerden sonra İLERLEME YOK uyarısı geldi")

# Tekrar koruması canlı: aynı odak hedefi art arda
msgs = [tool("focus_window", target=fname)[1] for _ in range(5)]
print("BİLGİ  tekrar koruması:", any("TEKRAR ENGELLENDİ" in m for m in msgs))

# kill_app: yalnız kendi kwrite'ımız (tam süreç adı)
err, t = tool("system", action="kill_app", query="kwrite")
print("BİLGİ  kill_app:", err, t[:120])
time.sleep(1.0)
gone = fname not in tool("windows")[1]
ok(gone, "kill_app KWrite penceresini kapattı")
print("DOSYA  kalan içerik:", repr(open(path).read()))
cleanup()
p.stdin.close()
print("canlı uçtan uca test geçti")
