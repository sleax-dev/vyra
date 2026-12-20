#!/usr/bin/env python3
"""Canlı erişilebilirlik testi (ekrana dokunur!): kendi açtığı KCalc'ta `snapshot` → kimlikle `click`: 7 + 5 = → 12.
Koordinat yok, yalnız erişilebilirlik kimlikleri. Açık bir KCalc varsa çalışmaz; bitince yalnız kendi KCalc'ını kapatır.
Kullanım: python3 scripts/live_a11y.py [vyra-mcp yolu]"""
import json, os, re, subprocess, sys, time

BIN = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
if subprocess.run(["pgrep", "-x", "kcalc"], capture_output=True).returncode == 0:
    print("DURDU  zaten açık bir KCalc var; çalıştırılmadı."); sys.exit(2)
p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(n, **a):
    r = call("tools/call", {"name": n, "arguments": a})["result"]
    return r["content"][0]["text"], bool(r.get("isError"))
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-a11y", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
calc = subprocess.Popen(["kcalc"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def ok(c, m):
    print(("TAMAM  " if c else "HATA   ") + m, flush=True)
    if not c: calc.terminate(); sys.exit(1)
snap = ""
for _ in range(30):
    snap, err = tool("snapshot", app="kcalc", max_nodes=300)
    if not err and "button" in snap: break
    time.sleep(0.3)
ok("button" in snap, "KCalc erişilebilirlik ağacı okundu")
def idof(name):
    m = re.search(r"\[(\d+)\] button \"" + re.escape(name) + "\"", snap)
    return int(m.group(1)) if m else None
for key in ["Yedi", "Topla", "Beş", "Eşittir"]:
    i = idof(key); ok(i is not None, f"düğme bulundu: {key} (id {i})")
    out, err = tool("click", id=i); ok(not err, f"click(id={i}): {out[:50]}"); time.sleep(0.4)
snap2, _ = tool("snapshot", app="kcalc", max_nodes=300)
ok(re.search(r"\b12\b", "\n".join(l for l in snap2.splitlines() if re.search(r"text|label", l))) is not None, "ekranda 12 görünüyor")
calc.terminate(); p.stdin.close()
print("canlı erişilebilirlik testi geçti")
