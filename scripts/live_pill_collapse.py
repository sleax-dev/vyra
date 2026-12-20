#!/usr/bin/env python3
"""Canlı pill küçülme testi (KDE; fareyi oynatır, ekrana dokunur!). Pill'e tıklanıp açılan boş yazı alanı, imleç çekilince
birkaç saniye içinde boşta hâline dönmeli (pencere 58 px). Yazı varsa açık kalmalı. Tuş göndermeden önce pill'in
klavye odağında olduğu doğrulanır (aksi hâlde tuşlar başka uygulamaya giderdi): odakta değilse yazma adımı atlanır."""
import json, os, subprocess, sys, time

BIN = os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
WIN = os.path.expanduser("~/.local/share/vyra/windows.json")
os.environ["YDOTOOL_SOCKET"] = f"/run/user/{os.getuid()}/.ydotool_socket"
pill = lambda: next((w for w in json.load(open(WIN)) if w["class"] == "vyra-app" and w["w"] < 600), None)
b = pill()
if not b:
    print("DURDU  vyra-app penceresi görünmüyor"); sys.exit(2)
p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-collapse", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
hover = lambda x, y: call("tools/call", {"name": "hover", "arguments": {"x": x, "y": y}})
cx, cy = b["x"] + b["w"] // 2, b["y"] + 12
away = (cx, b["y"] + b["h"] + 500)
def ok(c, m):
    print(("TAMAM  " if c else "HATA   ") + m, flush=True)
    if not c: p.stdin.close(); sys.exit(1)
def wait_h(h, secs):
    t = time.time()
    while time.time() - t < secs:
        if pill()["h"] == h: return True
        time.sleep(0.3)
    return pill()["h"] == h
def open_pill():
    hover(cx, cy); time.sleep(0.5)
    subprocess.run(["ydotool", "click", "0xC0"], check=True, capture_output=True); time.sleep(1.2)

ok(wait_h(58, 8), "başlangıç: pill boşta (58 px)")
open_pill()
ok(pill()["h"] > 58, "tıklayınca yazı alanı açıldı")
hover(*away)
ok(wait_h(58, 8), "boşken imleç çekilince 8 sn içinde eski küçük hâline döndü")
open_pill()
if pill()["active"]:
    subprocess.run(["ydotool", "type", "abc"], check=True, capture_output=True); time.sleep(0.4)
    hover(*away); time.sleep(9)
    ok(pill()["h"] > 58, "yazı varken imleç çekilince açık kaldı")
    if pill()["active"]:
        subprocess.run(["ydotool", "key", "29:1", "30:1", "30:0", "29:0", "14:1", "14:0"], check=True, capture_output=True)  # Ctrl+A, Backspace
        ok(wait_h(58, 10), "yazı silinince küçüldü")
    else:
        print("BİLGİ  pill odağı kaybetti; silme adımı atlandı (tuşlar başka uygulamaya gitmesin)")
else:
    print("BİLGİ  pill klavye odağında değil; yazma adımı atlandı")
    hover(*away); wait_h(58, 8)
subprocess.run(["ydotool", "key", "1:1", "1:0"], capture_output=True) if pill()["active"] else None
p.stdin.close()
print("canlı pill küçülme testi geçti")
