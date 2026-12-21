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
            "type_text", "key", "scroll", "open", "media", "system", "memory", "wait", "code", "projects", "consult", "listen",
            "act_batch", "vyra_status", "vyra_delegate", "vyra_stop"]
ok(names == sorted(EXPECTED), f"araçlar: {names}")
# Salt-okunur ipucu yalnız gerçekten yan etkisiz araçlarda olmalı (istemciler buna göre onay isteyebilir).
by = {t["name"]: t for t in call("tools/list")["result"]["tools"]}
# wait ve listen bilerek yok: wait ekranın oturmasını beklemek içindir (istemci salt-okunurları paralel çalıştırabilir), listen söz kutusunu boşaltır.
RO = {"monitors", "windows", "snapshot", "screenshot", "projects", "vyra_status"}
ro = {n for n, t in by.items() if (t.get("annotations") or {}).get("readOnlyHint") is True}
ok(ro == RO, f"readOnlyHint yalnız salt-okunur araçlarda: {sorted(ro)}")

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

# Fiziksel onay kapısı: model `confirmed=true` yollasa bile kapatma YAPILMAZ, yalnız onay isteği yazılır
# ve istek beklerken giriş araçları kapanır (model karta kendisi tıklayamaz).
for act in ("shutdown", "reboot"):
    r = tool("system", action=act, confirmed=True)
    t = r["content"][0]["text"]
    ok("ONAY BEKLENİYOR" in t and "kapatılıyor" not in t and "başlatılıyor" not in t, f"{act}: confirmed=true yok sayıldı, onay istendi")
pend = f"{data}/confirm/pending.txt"
ok(os.path.exists(pend) and oct(os.stat(pend).st_mode & 0o777) == "0o600", "bekleyen onay dosyası yalnız sahibine açık (0600)")
for name, args in [("click", {"x": 5, "y": 5}), ("key", {"combo": "Return"}), ("type_text", {"text": "x"}), ("open", {"target": "vyra-smoke-yok"})]:
    r = tool(name, **args)
    ok(r.get("isError") is True and "onay kartı" in r["content"][0]["text"], f"onay beklerken {name} kapalı")
os.remove(pend)
r = tool("open", target="vyra-smoke-yok")
ok("onay kartı" not in r["content"][0]["text"], "onay kalkınca giriş araçları yeniden açıldı")

# Genel yıkıcı eylem kapısı: Shift+Delete fiziksel onay kartı açar; Reddet gelince reddeder (beden yokken bile önce onay ister).
import threading
def reject_soon():
    for _ in range(50):
        if os.path.exists(pend):
            pid = open(pend).read().splitlines()[0]
            open(f"{data}/confirm/decision_{pid}.txt", "w").write("rejected\n")
            os.remove(pend)
            return
        time.sleep(0.05)
th = threading.Thread(target=reject_soon); th.start()
r = tool("key", combo="Shift+Delete")
th.join(timeout=5)
ok(r.get("isError") is True and "REDDEDİLDİ" in r["content"][0]["text"], "Shift+Delete onay kapısından geçti ve ret ile durduruldu")

p.stdin.close(); p.wait(timeout=5)
ok(not glob.glob(f"{data}/ipc/*.txt"), "çıkışta ipc dosyası silindi")

# --dry-run: yan etkili araçlar "yapılmadı" notu döner (hata değil), salt-okunur olanlar çalışır, kapatma kartı açılmaz.
data2 = tempfile.mkdtemp(prefix="vyra-smoke-dry-")
q = subprocess.Popen(["target/debug/vyra-mcp", "--dry-run"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=subprocess.DEVNULL, text=True, env={"VYRA_DATA_DIR": data2, "PATH": "/usr/bin"})
def qcall(method, params=None):
    global _id; _id += 1
    q.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": method, "params": params or {}}) + "\n"); q.stdin.flush()
    return json.loads(q.stdout.readline())
qcall("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "0"}})
q.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); q.stdin.flush()
def qtool(name, **args): return qcall("tools/call", {"name": name, "arguments": args})["result"]
for name, args in [("click", {"x": 5, "y": 5}), ("type_text", {"text": "x"}), ("key", {"combo": "Enter"}), ("open", {"target": "x"}),
                   ("system", {"action": "shutdown"}), ("system", {"action": "kill_app", "query": "x"}), ("media", {"action": "pause"}),
                   ("memory", {"action": "remember", "key": "k", "value": "v"}), ("clipboard", {"action": "write", "text": "x"}),
                   ("act_batch", {"steps": [{"action": "wait", "ms": 10}]}),
                   ("vyra_delegate", {"task": "test"}), ("vyra_stop", {})]:
    r = qtool(name, **args)
    ok(not r.get("isError") and r["content"][0]["text"].startswith("DRY RUN"), f"--dry-run: {name} {args.get('action', '')} yapılmadı notu döndü")
ok(not os.path.exists(f"{data2}/confirm/pending.txt"), "--dry-run: kapatma onay kartı istemedi")
ok(not os.path.exists(f"{data2}/runtime.lock"), "--dry-run: masaüstü kilidi alınmadı")
r = qtool("system", action="info")
ok(not r.get("isError") and not r["content"][0]["text"].startswith("DRY RUN"), "--dry-run: system info gerçekten çalıştı")
r = qtool("memory", action="list")
ok(not r["content"][0]["text"].startswith("DRY RUN"), "--dry-run: memory list gerçekten çalıştı")
q.stdin.close()

# --internal: öz-yineleme engeli (vyra-app kendi oturumunda vyra_delegate/vyra_stop çağıramaz).
data3 = tempfile.mkdtemp(prefix="vyra-smoke-int-")
qi = subprocess.Popen(["target/debug/vyra-mcp", "--internal"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                      stderr=subprocess.DEVNULL, text=True, env={"VYRA_DATA_DIR": data3, "PATH": "/usr/bin"})
def qicall(method, params=None):
    global _id; _id += 1
    qi.stdin.write(json.dumps({"jsonrpc": "2.0", "id": _id, "method": method, "params": params or {}}) + "\n"); qi.stdin.flush()
    return json.loads(qi.stdout.readline())
qicall("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "smoke", "version": "0"}})
qi.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); qi.stdin.flush()
r_int = qicall("tools/call", {"name": "vyra_delegate", "arguments": {"task": "test"}})["result"]
ok(r_int.get("isError") is True and "REDDEDİLDİ" in r_int["content"][0]["text"], "--internal: vyra_delegate öz-yineleme reddedildi")
r_int2 = qicall("tools/call", {"name": "vyra_stop", "arguments": {}})["result"]
ok(r_int2.get("isError") is True and "REDDEDİLDİ" in r_int2["content"][0]["text"], "--internal: vyra_stop öz-yineleme reddedildi")
qi.stdin.close(); qi.wait(timeout=5)

# connect/disconnect: sahte HOME'da; --yes olmadan yazmaz, --yes ile yedekli yazar, yalnız `vyra` anahtarını siler.
home = tempfile.mkdtemp(prefix="vyra-smoke-home-")
gem = f"{home}/.gemini/settings.json"
agy_cfg = f"{home}/.gemini/config/mcp_config.json"
def cli(*a):
    r = subprocess.run(["target/debug/vyra-mcp", *a], capture_output=True, text=True, env={"HOME": home, "PATH": "/usr/bin"})
    return r.returncode, r.stdout + r.stderr
os.makedirs(f"{home}/.gemini/config"); open(gem, "w").write('{"theme": "x", "mcpServers": {"baska": {"command": "y"}}}')
open(agy_cfg, "w").write('{"mcpServers": {"desktop": {"command": "python3"}}}')
c, o = cli("connect", "antigravity", "--yes")
ac = json.load(open(agy_cfg))
ok(c == 0 and ac["mcpServers"]["vyra"]["command"].endswith("vyra-mcp") and ac["mcpServers"]["desktop"]["command"] == "python3",
   "connect antigravity --yes: vyra eklendi, mevcut desktop korundu")
c, o = cli("disconnect", "antigravity", "--yes")
ac = json.load(open(agy_cfg))
ok(c == 0 and "vyra" not in ac["mcpServers"] and ac["mcpServers"]["desktop"]["command"] == "python3",
   "disconnect antigravity --yes: yalnız vyra çıkarıldı")
c, o = cli("connect", "gemini")
ok(c == 0 and "--yes" in o and "vyra" not in open(gem).read(), "connect (--yes yok): yalnız plan gösterdi, dosya değişmedi")
c, o = cli("connect", "gemini", "--yes")
cfg = json.load(open(gem))
ok(c == 0 and cfg["mcpServers"]["vyra"]["command"].endswith("vyra-mcp") and cfg["mcpServers"]["baska"]["command"] == "y" and cfg["theme"] == "x",
   "connect --yes: vyra eklendi, diğer girişler ve ayarlar korundu")
ok(len(glob.glob(f"{gem}.vyra-yedek-*")) == 1, "connect --yes: yedek alındı")
ok("zaten ekli" in cli("connect", "gemini", "--yes")[1], "connect ikinci kez: değişiklik yok")
c, o = cli("disconnect", "gemini", "--yes")
cfg = json.load(open(gem))
ok(c == 0 and "vyra" not in cfg["mcpServers"] and cfg["mcpServers"]["baska"]["command"] == "y", "disconnect --yes: yalnız vyra çıkarıldı")
open(gem, "w").write("{ // yorumlu\n}")
c, o = cli("connect", "gemini", "--yes")
ok(c == 1 and open(gem).read() == "{ // yorumlu\n}", "yorumlu JSON reddedildi, dosya ezilmedi")
ok(cli("connect", "yok-istemci")[0] == 2, "bilinmeyen istemci: kullanım hatası (2)")
ok(not os.path.exists(f"{home}/.local"), "connect veri dizini oluşturmadı")
print("duman testi (connect dahil) geçti")
