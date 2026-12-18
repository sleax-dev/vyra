#!/usr/bin/env python3
"""MCP sunucusu duman testi: araç listesi, jetonlu söz kapısı (doğru/yanlış jeton), beden hatası.
Kullanım: cargo build -p vyra-mcp && python3 scripts/smoke_mcp.py"""
import glob, json, os, socket, subprocess, sys, tempfile, time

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
ok(names == sorted(["listen", "snapshot", "screenshot", "code", "consult", "projects", "click", "type_text", "key", "scroll", "wait", "open", "media"]), f"araçlar: {names}")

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
p.stdin.close(); p.wait(timeout=5)
ok(not glob.glob(f"{data}/ipc/*.txt"), "çıkışta ipc dosyası silindi")
print("duman testi geçti")
