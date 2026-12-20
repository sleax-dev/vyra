#!/usr/bin/env python3
"""MCP sunucusu duman testi: araç listesi, jetonlu söz kapısı (doğru/yanlış jeton), beden hatası.
Kullanım: cargo build -p vyra-mcp && python3 scripts/smoke_mcp.py"""
import fcntl, glob, json, os, socket, subprocess, sys, tempfile, time

data = tempfile.mkdtemp(prefix="vyra-smoke-")
p = subprocess.Popen(["target/debug/vyra-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=subprocess.DEVNULL, text=True, env={"VYRA_DATA_DIR": data, "PATH": "/usr/bin"})
_id = 0
def call(method, params=None):
    global _id; _id += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": method, "params": params or {}}) + "\n"); p.stdin.flush()
    return json.loads(p.stdout.readline())
def tool(name, **args): return call("tools/call", {"name": name, "arguments": args})["result"]
def ok(cond, msg):
    print(("TAMAM  " if cond else "HATA   ") + msg)
    if not cond: sys.exit(1)

call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "0"}})
p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
names = sorted(t["name"] for t in call("tools/list")["result"]["tools"])
EXPECTED = ["monitors", "windows", "focus_window", "window_action", "clipboard", "snapshot", "screenshot", "click", "hover", "drag",
            "type_text", "key", "scroll", "open", "media", "system", "memory", "wait", "code", "projects", "consult", "listen"]
ok(names == sorted(EXPECTED), f"araçlar: {names}")

r = tool("listen", seconds=1)  # ilk listen söz kapısını yayınlar
ok(r["content"][0]["text"] == "sessizlik", "listen sessizlik döndü")
files = glob.glob(f"{data}/ipc/*.txt")
ok(len(files) == 1, "söz kapısı ilk listen'den sonra yayınlandı (ipc/<pid>.txt)")
port, token = open(files[0]).read().split()
ok(oct(os.stat(files[0]).st_mode & 0o777) == "0o600", "ipc dosyası yalnız sahibine açık (0600)")

def say(tok, line):
    s = socket.create_connection(("127.0.0.1", int(port))); s.sendall(f"{tok}\n{line}\n".encode()); time.sleep(0.2); s.close()
say("yanlis-jeton", "kötü komut")
r = tool("listen", seconds=1)
ok(r["content"][0]["text"] == "sessizlik", "yanlış jetonlu söz reddedildi")
say(token, "youtube'a aç")
r = tool("listen", seconds=3)
ok(r["content"][0]["text"] == "youtube'a aç", "doğru jetonlu söz ulaştı")
r = tool("click", id=1)
ok(r.get("isError") is True, "beden yokken click hata döner: " + r["content"][0]["text"])
r = tool("click")
ok(r.get("isError") is True, "id/x/y yoksa click hata döner")
# Tekrar koruması: yan etkisiz (bulunamayan hedef) aynı eylem 4. kez engellenir.
texts = [tool("focus_window", target="vyra-smoke-yok-pencere")["content"][0]["text"] for _ in range(4)]
ok("TEKRAR ENGELLENDİ" not in "".join(texts[:3]) and "TEKRAR ENGELLENDİ" in texts[3], "aynı eylem 4. kez engellendi")
ok("TEKRAR ENGELLENDİ" not in tool("focus_window", target="baska-hedef")["content"][0]["text"], "farklı eylem sayacı sıfırladı")

# Tek yazıcı: başka bir süreç runtime.lock'u tutarken eylem araçları beklemeli, sonra net hata vermeli.
lock = open(f"{data}/runtime.lock", "a+")
fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
t0 = time.time()
r = tool("open", target="vyra-smoke-yok")
dt = time.time() - t0
ok(r.get("isError") is True and "başka bir vyra istemcisi" in r["content"][0]["text"].lower() and dt >= 7,
   f"kilit başkasındayken eylem {dt:.1f} sn bekleyip hata verdi")
fcntl.flock(lock, fcntl.LOCK_UN); lock.close()
r = tool("open", target="vyra-smoke-yok")
ok("başka bir vyra istemcisi" not in r["content"][0]["text"].lower(), "kilit bırakılınca eylem yeniden çalıştı")

p.stdin.close(); p.wait(timeout=5)
ok(not glob.glob(f"{data}/ipc/*.txt"), "çıkışta ipc dosyası silindi")
print("duman testi geçti")
