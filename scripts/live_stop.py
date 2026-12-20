#!/usr/bin/env python3
"""Canlı Durdur testi (ekrana dokunur!): ayrı bir KWrite'a uzun metin yazılırken uygulamanın D-Bus `Stop` yöntemi
çağrılır; yazma yarıda kesilmeli ve araç DURDURULDU dönmeli. Açık bir KWrite varsa çalışmaz.
Kullanım: python3 scripts/live_stop.py"""
import json, os, subprocess, sys, tempfile, threading, time

BIN = os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
if subprocess.run(["pgrep", "-x", "kwrite"], capture_output=True).returncode == 0:
    print("DURDU  açık bir KWrite var; çalıştırılmadı."); sys.exit(2)
p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(name, **a):
    r = call("tools/call", {"name": name, "arguments": a})["result"]
    return bool(r.get("isError")), " | ".join(c.get("text", "") for c in r["content"])
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-stop", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()

path = os.path.join(tempfile.mkdtemp(prefix="vyra-stop-"), f"vyra-stop-{os.getpid()}.txt"); open(path, "w").close()
fname = os.path.basename(path)
kw = subprocess.Popen(["kwrite", path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def ok(c, m):
    print(("TAMAM  " if c else "HATA   ") + m, flush=True)
    if not c: kw.terminate(); sys.exit(1)
for _ in range(30):
    if any(fname in l and "[odakta]" in l for l in tool("windows")[1].split("\n")): break
    time.sleep(0.2)
ok(tool("focus_window", target=fname)[0] is False, "KWrite odakta")
TEXT = "a" * 400
res = {}
t = threading.Thread(target=lambda: res.update(r=tool("type_text", text=TEXT, app="kwrite")))
t.start()
time.sleep(1.5)
subprocess.run(["busctl", "--user", "call", "app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Stop"], check=True, capture_output=True)
stop_at = time.time()
t.join(timeout=60)
err, msg = res["r"]
ok(err and "DURDURULDU" in msg, f"type_text Durdur'dan sonra bıraktı: {msg[:90]}")
ok(time.time() - stop_at < 3, f"durma gecikmesi {time.time() - stop_at:.2f} sn")
subprocess.run(["busctl", "--user", "call", "app.vyra.desktop.Pill", "/app/vyra/Pill", "app.vyra.Pill", "Stop"], check=True, capture_output=True)
time.sleep(0.4)
# Durdur sonrası yeni istek (150 ms'lik pencere geçince) normal çalışır
time.sleep(0.5)
err, msg = tool("type_text", text="devam", app="kwrite")
ok(not err, "Durdur'dan sonra yeni eylem yeniden çalışıyor: " + msg[:60])
kw.terminate(); p.stdin.close()
print("canlı durdur testi geçti")
