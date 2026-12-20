#!/usr/bin/env python3
"""Canlı mikrofon-kaybı testi (yalnız Vyra'nın KENDİ yakalama akışına dokunur, başka sesi etkilemez).
Önce uygulamayı günlük dosyasıyla başlatın ve sesli oturumun açık olmasını bekleyin (always_listen):
  PATH=/tmp/vyra-fakebin:$PATH ~/.local/share/vyra/bin/vyra-app > /tmp/vyra-app.log 2>&1 &
Sonra: python3 scripts/live_mic.py /tmp/vyra-app.log
PipeWire'da akış düğümünü sunucu tarafında yok eder (fiş çekme/ses sunucusu yeniden başlama benzeri); uygulama
'kesildi' ve 'yeniden bağlandı' yazmalı, hata satırı seli olmamalı."""
import json, subprocess, sys, time
log = sys.argv[1]
def lines(): return open(log, errors="replace").read().splitlines()
before = len(lines())
nodes = [o for o in json.loads(subprocess.check_output(["pw-dump"])) if o.get("info", {}).get("props", {}).get("node.name") == "alsa_capture.vyra-app"]
if not nodes:
    print("DURDU  vyra-app yakalama akışı yok (sesli oturum açık mı?)"); sys.exit(2)
for n in nodes: subprocess.run(["pw-cli", "destroy", str(n["id"])], capture_output=True)
t0 = time.time()
while time.time() - t0 < 20:
    new = lines()[before:]
    if any("yeniden bağlandı" in l or "yeniden bağlanamadı" in l for l in new): break
    time.sleep(0.5)
new = lines()[before:]
def ok(c, m):
    print(("TAMAM  " if c else "HATA   ") + m); 
    if not c: sys.exit(1)
ok(any("mikrofon akışı kesildi" in l for l in new), "kopma algılandı")
ok(any("yeniden bağlandı" in l for l in new), f"yeniden bağlandı ({time.time() - t0:.1f} sn)")
ok(sum("ses akışı hatası" in l for l in new) <= 3, f"hata günlüğü seli yok ({sum('ses akışı hatası' in l for l in new)} satır)")
print("canlı mikrofon testi geçti")
