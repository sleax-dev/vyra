#!/usr/bin/env python3
"""Canlı onay-kartı testi (fareyi oynatır, ekrana dokunur!). KENDİ örneğinizi şöyle başlatın:
  PATH="$PWD/scripts/fakebin:$PATH" VYRA_SHOW_IN_CAPTURE=1 ~/.local/share/vyra/bin/vyra-app
(scripts/fakebin/systemctl: çağrıyı bir günlüğe yazan sahte betik; gerçek kapatma ASLA tetiklenmez).
Düğme konumları pill penceresinin gerçek yerinden hesaplanır (windows.json): Onayla = (x+397, y+24), Reddet = (x+344, y+24).
Sınanan: hareket + sentetik tıklama ONAYLAMAZ; Reddet çalışır; model onay veremez ve girişler kapalıdır."""
import json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
BIN = os.path.expanduser("~/.local/share/vyra/bin/vyra-mcp")
def pill_buttons():
    """(Onayla, Reddet) ekran koordinatları; pill hangi monitörde olursa olsun."""
    d = json.load(open(os.path.expanduser("~/.local/share/vyra/windows.json")))
    ws = d if isinstance(d, list) else d.get("windows", d)
    w = next(w for w in ws if w.get("class") == "vyra-app" and w.get("w", 0) < 600)
    return (w["x"] + 397, w["y"] + 24), (w["x"] + 344, w["y"] + 24)
os.environ["YDOTOOL_SOCKET"] = f"/run/user/{os.getuid()}/.ydotool_socket"
PEND = os.path.expanduser("~/.local/share/vyra/confirm/pending.txt")
FAKE_LOG = "/tmp/vyra-fake-systemctl.log"
if "scripts/fakebin" not in open(f"/proc/{subprocess.check_output(['pgrep','-x','vyra-app']).split()[0].decode()}/environ").read():
    print("DURDU  vyra-app sahte systemctl PATH'i olmadan çalışıyor; gerçek kapatma riski var."); sys.exit(2)
p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
_id = 0
def call(m, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": m, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(name, **a):
    r = call("tools/call", {"name": name, "arguments": a})["result"]
    return bool(r.get("isError")), " | ".join(c.get("text", "") for c in r["content"])
def ok(c, m):
    print(("TAMAM  " if c else "HATA   ") + m, flush=True)
    if not c: sys.exit(1)
yd = lambda *a: subprocess.run(["ydotool", *a], check=True, capture_output=True)
call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "live-confirm", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
if os.path.exists(PEND): os.remove(PEND); time.sleep(1.2)
if os.path.exists(FAKE_LOG): os.remove(FAKE_LOG)
fake_calls = lambda: open(FAKE_LOG).read() if os.path.exists(FAKE_LOG) else ""

def scenario(name, which, expect_pending_after):
    target = pill_buttons()[which]
    e, t = tool("hover", x=target[0], y=target[1]); ok(not e, f"{name}: imleç hedefe yerleşti")
    time.sleep(0.5)
    e, t = tool("system", action="shutdown", confirmed=True)
    ok("ONAY BEKLENİYOR" in t, f"{name}: kapatma isteği yalnız onay bekliyor (confirmed=true yok sayıldı)")
    e, t = tool("click", x=5, y=5)
    ok(e and "onay kartı" in t, f"{name}: model onay beklerken tıklayamıyor")
    time.sleep(2.0)
    # Kullanıcı kartı okurken fareyi oynatıyormuş gibi: sanal aygıttan hareket, hemen ardından tıklama.
    yd("mousemove", "-x", "4", "-y", "0"); yd("mousemove", "-x", "-4", "-y", "0")
    yd("click", "0xC0"); time.sleep(1.2)
    ok(os.path.exists(PEND) == expect_pending_after, f"{name}: bekleyen istek {'durur' if expect_pending_after else 'kalktı'}")
    ok(fake_calls() == "", f"{name}: sahte systemctl çağrılmadı (kapatma tetiklenmedi)")

scenario("ONAYLA (sentetik)", 0, True)   # reddedilmeli: istek yerinde kalır
if os.path.exists(PEND): os.remove(PEND); time.sleep(1.2)
scenario("REDDET", 1, False)             # reddet çalışır: istek kalkar
e, t = tool("open", target="vyra-smoke-yok")
ok("onay kartı" not in t, "karar sonrası giriş araçları yeniden açıldı")
p.stdin.close()
print("canlı onay testi geçti (gerçek fiziksel tıklamayla ONAY yolu bu betikte test edilemez; elle dene)")
