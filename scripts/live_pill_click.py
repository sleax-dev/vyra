#!/usr/bin/env python3
"""Canlı pill tıklama-bölgesi testi (KDE; fareyi oynatır, ekrana dokunur!). Pill penceresi sabit genişliktedir ama görünen
kısmı daha küçüktür; saydam kısım altındaki uygulamanın tıklamasını YUTMAMALI.
KWrite'ı pill penceresinin altına koyar, KCalc'ı öne alır, sonra üç noktaya tıklar ve KWrite'ın etkinleşip etkinleşmediğine bakar:
  1) pill penceresinin boş köşesi  → tıklama KWrite'a geçmeli (etkinleşir)
  2) pill'in görünen gövdesi        → pill alır (KWrite etkinleşmez)
  3) pill penceresinin dışı        → KWrite'a geçer (kontrol: test düzeneği çalışıyor)
Açık KWrite/KCalc varsa çalışmaz."""
import json, os, subprocess, sys, time

BIN = os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
WIN = os.path.join(os.path.expanduser("~/.local/share/vyra"), "windows.json")
os.environ["YDOTOOL_SOCKET"] = f"/run/user/{os.getuid()}/.ydotool_socket"
for n in ("kwrite", "kcalc"):
    if subprocess.run(["pgrep", "-x", n], capture_output=True).returncode == 0:
        print(f"DURDU  açık bir {n} var; çalıştırılmadı."); sys.exit(2)
wins = lambda: json.load(open(WIN))
find = lambda c: next((w for w in wins() if c in w["class"].lower()), None)
pill = find("vyra-app")
if not pill:
    print("DURDU  vyra-app penceresi görünmüyor"); sys.exit(2)
px, py, pw, ph = pill["x"], pill["y"], pill["w"], pill["h"]

p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-pill", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
hover = lambda x, y: call("tools/call", {"name": "hover", "arguments": {"x": x, "y": y}})

def kwin(name, js):
    path = f"/tmp/{name}.js"; open(path, "w").write(js)
    q = lambda *a: subprocess.run(["qdbus6", "org.kde.KWin", "/Scripting", *a], capture_output=True)
    q("org.kde.kwin.Scripting.unloadScript", name); q("org.kde.kwin.Scripting.loadScript", path, name)
    q("org.kde.kwin.Scripting.start"); time.sleep(1.5); q("org.kde.kwin.Scripting.unloadScript", name)
def move(cls, x, y, w, h):
    return f"for (const w of workspace.windowList()) if (w.resourceClass.toString()=='{cls}') {{ w.frameGeometry = {{x:{x}, y:{y}, width:{w}, height:{h}}}; }}"

kw = subprocess.Popen(["kwrite", "/tmp/vyra-pill-scratch.txt"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
kc = None
def fail(m):
    print("HATA   " + m); kw.kill(); kc and kc.kill(); sys.exit(1)
try:
    for _ in range(40):
        if find("kwrite"): break
        time.sleep(0.25)
    time.sleep(2.0)
    for _ in range(4):
        kwin("pt-kw", move("org.kde.kwrite", px - 100, max(0, py - 20), 900, 500))
        if find("kwrite")["x"] > 1000 or px < 1000: break
    kc = subprocess.Popen(["kcalc"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    for _ in range(40):
        if find("kcalc") and find("kcalc")["active"]: break
        time.sleep(0.25)
    time.sleep(1.5)
    for _ in range(3):
        kwin("pt-kc", move("org.kde.kcalc", 200, 300, 400, 400))
        if find("kcalc")["x"] < 1000: break
    k = find("kwrite")
    kx0, ky0, kx1, ky1 = k["x"], k["y"], k["x"] + k["w"], k["y"] + k["h"]
    # pill'in görünen gövdesi pencerenin üst-ortasında; boş köşe sol uçta.
    pts = [("pill penceresinin boş köşesi", px + 8, py + 15, True),
           ("pill'in görünen gövdesi", px + pw // 2, py + 12, False),
           ("pill penceresinin dışı (kontrol)", min(kx1 - 30, px + pw + 60), min(ky1 - 30, py + 250), True)]
    for name, x, y, want in pts:
        if not (kx0 <= x < kx1 and ky0 <= y < ky1):
            fail(f"{name}: nokta ({x},{y}) KWrite penceresinin dışında kaldı; düzenek kurulamadı")
        kwin("pt-kc2", "for (const w of workspace.windowList()) if (w.resourceClass.toString()=='org.kde.kcalc') workspace.activeWindow = w;")
        if not find("kcalc")["active"]: fail(f"{name}: KCalc öne alınamadı")
        hover(x, y); time.sleep(0.4)
        subprocess.run(["ydotool", "click", "0xC0"], check=True, capture_output=True); time.sleep(0.8)
        if not want:  # pill'e tıklamak onu açar; bir sonraki nokta/koşu için Escape ile kapat
            subprocess.run(["ydotool", "key", "1:1", "1:0"], capture_output=True); time.sleep(1.0)
        got = find("kwrite")["active"]
        print(("TAMAM  " if got == want else "HATA   ") + f"{name} ({x},{y}): tıklama {'geçti' if got else 'tutuldu'}" + ("" if got == want else f" (beklenen: {'geçmeli' if want else 'tutulmalı'})"), flush=True)
        if got != want: fail("tıklama bölgesi beklenenden farklı")
    print("canlı pill tıklama testi geçti")
finally:
    kw.kill(); kc and kc.kill(); p.stdin.close()
